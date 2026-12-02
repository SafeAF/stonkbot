-- Immutable bounded IEX minute observation capture; this grants no trading or
-- protected scientific authority. Connection debits precede network access.
CREATE TABLE quant.market_stream_plans (
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),
 definition jsonb NOT NULL CHECK(octet_length(definition::text)<=65536)
 CHECK(definition->>'schema' IS NOT DISTINCT FROM 'market-stream-plan/1' AND definition->>'feed' IS NOT DISTINCT FROM 'iex')
 CHECK((definition->>'max_connections')::integer IS NOT NULL AND (definition->>'max_connections')::integer BETWEEN 1 AND 8)
 CHECK((definition->>'max_frames')::integer IS NOT NULL AND (definition->>'max_frames')::integer BETWEEN 1 AND 10000)
 CHECK((definition->>'max_total_bytes')::bigint IS NOT NULL AND (definition->>'max_total_bytes')::bigint BETWEEN 1024 AND 67108864)
 CHECK((definition->>'max_frame_bytes')::integer IS NOT NULL AND (definition->>'max_frame_bytes')::integer BETWEEN 1024 AND 262144)
 CHECK((definition->>'max_observations')::integer IS NOT NULL AND (definition->>'max_observations')::integer BETWEEN 1 AND 100000)
 CHECK((definition->>'minimum_interval_seconds')::integer IS NOT NULL AND (definition->>'minimum_interval_seconds')::integer BETWEEN 1 AND 300)
 CHECK((definition->>'not_before')::bigint IS NOT NULL AND (definition->>'expires_at')::bigint IS NOT NULL AND (definition->>'not_before')::bigint>=0 AND (definition->>'expires_at')::bigint>(definition->>'not_before')::bigint AND (definition->>'expires_at')::numeric-(definition->>'not_before')::numeric<=86400),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE quant.market_stream_attempts (
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),
 plan_id text NOT NULL REFERENCES quant.market_stream_plans(id),
 ordinal integer NOT NULL CHECK(ordinal BETWEEN 1 AND 8),
 build_hash text NOT NULL CHECK(build_hash ~ '^[0-9a-f]{64}$'),
 principal text NOT NULL DEFAULT session_user,
 started_at timestamptz NOT NULL DEFAULT clock_timestamp(),UNIQUE(plan_id,ordinal)
);
CREATE TABLE quant.market_stream_frames (
 attempt_id text NOT NULL REFERENCES quant.market_stream_attempts(id),
 sequence bigint NOT NULL CHECK(sequence>0),
 received_at_ns bigint NOT NULL CHECK(received_at_ns>=0),
 raw_hash text NOT NULL CHECK(raw_hash ~ '^[0-9a-f]{64}$'),
 bytes integer NOT NULL CHECK(bytes BETWEEN 0 AND 262144),
 normalized_hash text CHECK(normalized_hash ~ '^[0-9a-f]{64}$'),
 observations integer NOT NULL CHECK(observations BETWEEN 0 AND 1024),
 disposition text NOT NULL CHECK(disposition IN('control','observations','rejected')),
 CHECK((observations>0 AND normalized_hash IS NOT NULL AND disposition='observations') OR (observations=0 AND normalized_hash IS NULL AND disposition IN('control','rejected'))),
 PRIMARY KEY(attempt_id,sequence)
);
CREATE TABLE quant.market_stream_endings (
 attempt_id text PRIMARY KEY REFERENCES quant.market_stream_attempts(id),
 receipt jsonb NOT NULL CHECK(octet_length(receipt::text)<=65536),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_market_stream_plans BEFORE UPDATE OR DELETE ON quant.market_stream_plans FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_market_stream_attempts BEFORE UPDATE OR DELETE ON quant.market_stream_attempts FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_market_stream_frames BEFORE UPDATE OR DELETE ON quant.market_stream_frames FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_market_stream_endings BEFORE UPDATE OR DELETE ON quant.market_stream_endings FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
REVOKE ALL ON quant.market_stream_plans,quant.market_stream_attempts,quant.market_stream_frames,quant.market_stream_endings FROM PUBLIC;

CREATE FUNCTION quant.reserve_market_stream(p_plan text,p_build text) RETURNS text
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE d jsonb;n integer;result text;now_seconds bigint;
BEGIN
 IF session_user NOT IN('kerrco_ingest','kerrco_admin') THEN RAISE EXCEPTION 'Actual ingestion principal required';END IF;
 PERFORM pg_advisory_xact_lock(71715561298381);
 SELECT definition INTO STRICT d FROM quant.market_stream_plans WHERE id=p_plan;
 now_seconds:=floor(extract(epoch FROM clock_timestamp()))::bigint;
 IF now_seconds<(d->>'not_before')::bigint OR now_seconds>=(d->>'expires_at')::bigint THEN RAISE EXCEPTION 'Stream plan outside frozen window';END IF;
 IF EXISTS(SELECT 1 FROM quant.market_stream_attempts a WHERE NOT EXISTS(SELECT 1 FROM quant.market_stream_endings e WHERE e.attempt_id=a.id)) THEN RAISE EXCEPTION 'Prior stream attempt unresolved; close it explicitly before reconnecting';END IF;
 SELECT count(*)+1 INTO n FROM quant.market_stream_attempts WHERE plan_id=p_plan;
 IF n>(d->>'max_connections')::integer THEN RAISE EXCEPTION 'Stream connection allowance exhausted';END IF;
 IF (SELECT count(*) FROM quant.market_stream_attempts WHERE started_at>=date_trunc('day',clock_timestamp() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC')>=100 THEN RAISE EXCEPTION 'Daily stream connection allowance exhausted';END IF;
 IF EXISTS(SELECT 1 FROM quant.market_stream_attempts WHERE started_at>clock_timestamp()-make_interval(secs=>(d->>'minimum_interval_seconds')::integer)) THEN RAISE EXCEPTION 'Stream connection pacing required';END IF;
 IF (SELECT coalesce(sum(bytes),0) FROM quant.market_stream_frames f JOIN quant.market_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=p_plan)>=(d->>'max_total_bytes')::bigint OR
 (SELECT count(*) FROM quant.market_stream_frames f JOIN quant.market_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=p_plan)>=(d->>'max_frames')::bigint THEN RAISE EXCEPTION 'Retained stream byte/frame allowance exhausted';END IF;
 result:=encode(sha256(convert_to('market-stream-attempt/1:'||p_plan||':'||n::text,'UTF8')),'hex');
 INSERT INTO quant.market_stream_attempts(id,plan_id,ordinal,build_hash)VALUES(result,p_plan,n,p_build);
 RETURN result;
END$$;
REVOKE ALL ON FUNCTION quant.reserve_market_stream(text,text) FROM PUBLIC;

-- Apply aggregate limits and the current frozen rights/window even to direct
-- SQL from the ingestion capability. Closing a receipt never refunds them.
CREATE FUNCTION quant.guard_market_stream_frame() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE d jsonb;p text;frames bigint;total bigint;observations bigint;previous bigint;now_ns numeric;
BEGIN
 PERFORM pg_advisory_xact_lock(71715561298381);
 SELECT a.plan_id,plan.definition INTO STRICT p,d FROM quant.market_stream_attempts a JOIN quant.market_stream_plans plan ON plan.id=a.plan_id WHERE a.id=NEW.attempt_id;
 now_ns:=floor(extract(epoch FROM clock_timestamp())*1000000000);
 IF EXISTS(SELECT 1 FROM quant.market_stream_endings WHERE attempt_id=NEW.attempt_id) THEN RAISE EXCEPTION 'Stream attempt already terminal';END IF;
 IF now_ns<(d->>'not_before')::numeric*1000000000 OR now_ns>=(d->>'expires_at')::numeric*1000000000 OR
  (d->'license'->>'expires_at')::numeric*1000000000<=now_ns OR
  d->'license'->>'storage_permitted' IS DISTINCT FROM 'true' OR d->'license'->>'research_permitted' IS DISTINCT FROM 'true' OR
  d->'license'->>'expires_at' IS NULL THEN RAISE EXCEPTION 'Stream window or current source rights expired';END IF;
 SELECT count(*),coalesce(sum(f.bytes),0),coalesce(sum(f.observations),0),coalesce(max(f.received_at_ns),0) INTO frames,total,observations,previous FROM quant.market_stream_frames f JOIN quant.market_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=p;
 IF frames+1>(d->>'max_frames')::bigint OR total+NEW.bytes>(d->>'max_total_bytes')::bigint OR observations+NEW.observations>(d->>'max_observations')::bigint OR NEW.bytes>(d->>'max_frame_bytes')::integer THEN RAISE EXCEPTION 'Frozen stream frame/byte/observation allowance exhausted';END IF;
 IF NEW.received_at_ns<previous OR NEW.received_at_ns>now_ns OR NEW.received_at_ns<now_ns-5000000000 OR NEW.received_at_ns<(d->>'not_before')::numeric*1000000000 OR NEW.received_at_ns>=(d->>'expires_at')::numeric*1000000000 THEN RAISE EXCEPTION 'Stale, backwards or future stream receipt clock';END IF;
 IF NEW.sequence<>(SELECT coalesce(max(sequence),0)+1 FROM quant.market_stream_frames WHERE attempt_id=NEW.attempt_id) THEN RAISE EXCEPTION 'Stream frame sequence must be contiguous';END IF;
 RETURN NEW;
END$$;
REVOKE ALL ON FUNCTION quant.guard_market_stream_frame() FROM PUBLIC;
CREATE TRIGGER bounded_market_stream_frame BEFORE INSERT ON quant.market_stream_frames FOR EACH ROW EXECUTE FUNCTION quant.guard_market_stream_frame();
CREATE FUNCTION quant.serialize_market_stream_ending() RETURNS trigger
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
BEGIN
 PERFORM pg_advisory_xact_lock(71715561298381);
 RETURN NEW;
END$$;
REVOKE ALL ON FUNCTION quant.serialize_market_stream_ending() FROM PUBLIC;
CREATE TRIGGER serialize_market_stream_ending BEFORE INSERT ON quant.market_stream_endings FOR EACH ROW EXECUTE FUNCTION quant.serialize_market_stream_ending();
