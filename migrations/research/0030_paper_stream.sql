-- Private paper trade-update evidence. No new account, session, order or capital authority.
CREATE TABLE quant.paper_stream_plans(
 id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),
 lane_id text NOT NULL REFERENCES quant.execution_definitions(id),
 definition jsonb NOT NULL CHECK(octet_length(definition::text)<=65536)
 CHECK(definition->>'schema' IS NOT DISTINCT FROM 'paper-stream-plan/1')
 CHECK(definition->>'lane_id' IS NOT DISTINCT FROM lane_id)
 CHECK(definition->>'build_hash' IS NOT NULL AND definition->>'build_hash'~'^[0-9a-f]{64}$')
 CHECK(definition->>'bundle_id' IS NOT NULL AND definition->>'bundle_id'~'^[0-9a-f]{64}$')
 CHECK((definition->>'max_connections')::integer IS NOT NULL AND (definition->>'max_connections')::integer BETWEEN 1 AND 8)
 CHECK((definition->>'max_frames')::integer IS NOT NULL AND (definition->>'max_frames')::integer BETWEEN 1 AND 10000)
 CHECK((definition->>'max_frame_bytes')::integer IS NOT NULL AND (definition->>'max_frame_bytes')::integer BETWEEN 1024 AND 262144)
 CHECK((definition->>'max_total_bytes')::bigint IS NOT NULL AND (definition->>'max_total_bytes')::bigint BETWEEN 1024 AND 67108864)
 CHECK((definition->>'minimum_interval_seconds')::integer IS NOT NULL AND (definition->>'minimum_interval_seconds')::integer BETWEEN 1 AND 300)
 CHECK((definition->>'max_wall_seconds')::integer IS NOT NULL AND (definition->>'max_wall_seconds')::integer BETWEEN 1 AND 3600)
 CHECK((definition->>'maximum_idle_seconds')::integer IS NOT NULL AND (definition->>'maximum_idle_seconds')::integer BETWEEN 1 AND 120)
 CHECK((definition->>'not_before')::bigint IS NOT NULL AND (definition->>'expires_at')::bigint IS NOT NULL AND (definition->>'not_before')::bigint>=0 AND (definition->>'expires_at')::numeric>(definition->>'not_before')::numeric AND (definition->>'expires_at')::numeric-(definition->>'not_before')::numeric<=86400)
 CHECK(definition->'license'->>'ai_use_permitted' IS NOT DISTINCT FROM 'false'),
 principal text NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE quant.paper_stream_attempts(
 id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),plan_id text NOT NULL REFERENCES quant.paper_stream_plans(id),ordinal integer NOT NULL CHECK(ordinal BETWEEN 1 AND 8),
 build_hash text NOT NULL CHECK(build_hash~'^[0-9a-f]{64}$'),principal text NOT NULL DEFAULT session_user,started_at timestamptz NOT NULL DEFAULT clock_timestamp(),UNIQUE(plan_id,ordinal)
);
CREATE TABLE quant.paper_stream_preflights(
 attempt_id text PRIMARY KEY REFERENCES quant.paper_stream_attempts(id),receipt_hash text NOT NULL CHECK(receipt_hash~'^[0-9a-f]{64}$'),account_matched boolean NOT NULL,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE quant.paper_stream_frames(
 attempt_id text NOT NULL REFERENCES quant.paper_stream_attempts(id),sequence bigint NOT NULL CHECK(sequence>0),received_at_ns bigint NOT NULL CHECK(received_at_ns>=0),
 raw_hash text NOT NULL CHECK(raw_hash~'^[0-9a-f]{64}$'),bytes integer NOT NULL CHECK(bytes BETWEEN 0 AND 262144),
 disposition text NOT NULL CHECK(disposition IN('control','trade_update','rejected')),PRIMARY KEY(attempt_id,sequence)
);
CREATE TABLE quant.paper_stream_endings(
 attempt_id text PRIMARY KEY REFERENCES quant.paper_stream_attempts(id),
 outcome text NOT NULL CHECK(outcome IN('operator_closed_unresolved','bounded_window_complete','capture_allowance_exhausted','idle_or_handshake_timeout','operator_interrupted','provider_closed','capture_failed')),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE quant.paper_stream_recovery_links(
 id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),plan_id text NOT NULL REFERENCES quant.paper_stream_plans(id),recovery_hash text NOT NULL CHECK(recovery_hash~'^[0-9a-f]{64}$'),
 record jsonb NOT NULL CHECK(octet_length(record::text)<=65536),principal text NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp(),UNIQUE(plan_id,recovery_hash)
);
CREATE TABLE quant.paper_stream_handoffs(
 predecessor_plan_id text PRIMARY KEY REFERENCES quant.paper_stream_plans(id),successor_plan_id text NOT NULL UNIQUE REFERENCES quant.paper_stream_plans(id),
 recovery_link_id text NOT NULL REFERENCES quant.paper_stream_recovery_links(id),principal text NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp(),CHECK(predecessor_plan_id<>successor_plan_id)
);
CREATE FUNCTION quant.paper_stream_principal() RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
BEGIN IF session_user<>'kerrco_broker' AND NOT(session_user='kerrco_admin' AND current_database()='kerrco_quant_test') THEN RAISE EXCEPTION 'Actual isolated paper broker principal required';END IF;END$$;
REVOKE ALL ON FUNCTION quant.paper_stream_principal() FROM PUBLIC;
CREATE FUNCTION quant.guard_paper_stream_plan() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE d jsonb;
BEGIN
 PERFORM quant.paper_stream_principal();
 SELECT definition INTO STRICT d FROM quant.execution_definitions WHERE id=NEW.lane_id;
 IF d->>'environment' IS DISTINCT FROM 'alpaca_paper' OR NEW.definition->>'account_id' IS DISTINCT FROM d->>'account_id' THEN RAISE EXCEPTION 'Paper stream lane/account binding absent';END IF;
 NEW.principal:=session_user;RETURN NEW;
END$$;
-- Bundle identity is verified against the typed loaded lane by the command;
-- SQL separately protects immutable exact lane/account and every resource cap.
CREATE TRIGGER bound_paper_stream_plan BEFORE INSERT ON quant.paper_stream_plans FOR EACH ROW EXECUTE FUNCTION quant.guard_paper_stream_plan();
CREATE FUNCTION quant.reserve_paper_stream(p_plan text,p_build text) RETURNS text LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE d jsonb;n integer;result text;t bigint;
BEGIN
 PERFORM quant.paper_stream_principal();PERFORM pg_advisory_xact_lock(71715561298391);
 SELECT definition INTO STRICT d FROM quant.paper_stream_plans WHERE id=p_plan;t:=floor(extract(epoch FROM clock_timestamp()))::bigint;
 IF d->>'build_hash' IS DISTINCT FROM p_build OR t<(d->>'not_before')::bigint OR t>=(d->>'expires_at')::bigint OR (d->'license'->>'expires_at')::bigint IS NULL OR t>=(d->'license'->>'expires_at')::bigint OR d->'license'->>'storage_permitted' IS DISTINCT FROM 'true' OR d->'license'->>'research_permitted' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'Paper capture outside frozen build/window/rights';END IF;
 IF EXISTS(SELECT 1 FROM quant.paper_stream_attempts a WHERE NOT EXISTS(SELECT 1 FROM quant.paper_stream_endings e WHERE e.attempt_id=a.id)) THEN RAISE EXCEPTION 'Prior paper capture attempt unresolved; close explicitly';END IF;
 IF EXISTS(SELECT 1 FROM quant.paper_stream_recovery_links WHERE plan_id=p_plan) OR EXISTS(SELECT 1 FROM quant.paper_stream_handoffs WHERE predecessor_plan_id=p_plan) THEN RAISE EXCEPTION 'Paper capture plan sealed by recovery/handoff';END IF;
 IF d->>'predecessor_plan_id' IS NOT NULL AND NOT EXISTS(SELECT 1 FROM quant.paper_stream_handoffs WHERE predecessor_plan_id=d->>'predecessor_plan_id' AND successor_plan_id=p_plan) THEN RAISE EXCEPTION 'Observation predecessor requires audited handoff';END IF;
 IF EXISTS(SELECT 1 FROM quant.paper_stream_attempts a JOIN quant.paper_stream_plans p ON p.id=a.plan_id WHERE p.lane_id=d->>'lane_id' AND a.plan_id<>p_plan) AND NOT EXISTS(SELECT 1 FROM quant.paper_stream_handoffs WHERE successor_plan_id=p_plan) THEN RAISE EXCEPTION 'Later account observation plan requires audited handoff';END IF;
 SELECT count(*)+1 INTO n FROM quant.paper_stream_attempts WHERE plan_id=p_plan;
 IF n>(d->>'max_connections')::integer OR (SELECT count(*) FROM quant.paper_stream_attempts WHERE started_at>=date_trunc('day',clock_timestamp() AT TIME ZONE 'UTC') AT TIME ZONE 'UTC')>=100 THEN RAISE EXCEPTION 'Paper connection allowance exhausted';END IF;
 IF EXISTS(SELECT 1 FROM quant.paper_stream_attempts WHERE started_at>clock_timestamp()-make_interval(secs=>(d->>'minimum_interval_seconds')::integer)) THEN RAISE EXCEPTION 'Paper connection pacing required';END IF;
 IF (SELECT count(*) FROM quant.paper_stream_frames f JOIN quant.paper_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=p_plan)>=(d->>'max_frames')::bigint OR (SELECT coalesce(sum(bytes),0) FROM quant.paper_stream_frames f JOIN quant.paper_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=p_plan)>=(d->>'max_total_bytes')::bigint THEN RAISE EXCEPTION 'Paper frame allowance exhausted';END IF;
 result:=encode(sha256(convert_to('paper-stream-attempt/1:'||p_plan||':'||n::text,'UTF8')),'hex');
 INSERT INTO quant.paper_stream_attempts(id,plan_id,ordinal,build_hash)VALUES(result,p_plan,n,p_build);RETURN result;
END$$;
CREATE FUNCTION quant.guard_paper_stream_receipt() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE d jsonb;p text;frames bigint;total bigint;previous bigint;now_ns numeric;
BEGIN
 PERFORM quant.paper_stream_principal();PERFORM pg_advisory_xact_lock(71715561298391);
 SELECT a.plan_id,s.definition INTO STRICT p,d FROM quant.paper_stream_attempts a JOIN quant.paper_stream_plans s ON s.id=a.plan_id WHERE a.id=NEW.attempt_id;
 IF TG_TABLE_NAME='paper_stream_endings' THEN RETURN NEW;END IF;
 now_ns:=floor(extract(epoch FROM clock_timestamp())*1000000000);
 IF EXISTS(SELECT 1 FROM quant.paper_stream_endings WHERE attempt_id=NEW.attempt_id) THEN RAISE EXCEPTION 'Paper attempt already terminal';END IF;
 IF now_ns<(d->>'not_before')::numeric*1000000000 OR now_ns>=(d->>'expires_at')::numeric*1000000000 OR (d->'license'->>'expires_at')::numeric*1000000000<=now_ns OR d->'license'->>'expires_at' IS NULL OR d->'license'->>'storage_permitted' IS DISTINCT FROM 'true' OR d->'license'->>'research_permitted' IS DISTINCT FROM 'true' THEN RAISE EXCEPTION 'Paper capture current window/rights expired';END IF;
 IF TG_TABLE_NAME='paper_stream_preflights' THEN RETURN NEW;END IF;
 IF NOT EXISTS(SELECT 1 FROM quant.paper_stream_preflights WHERE attempt_id=NEW.attempt_id AND account_matched) THEN RAISE EXCEPTION 'Paper frame requires bound exact-account preflight';END IF;
 SELECT count(*),coalesce(sum(bytes),0),coalesce(max(received_at_ns),0) INTO frames,total,previous FROM quant.paper_stream_frames f JOIN quant.paper_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=p;
 IF frames+1>(d->>'max_frames')::bigint OR total+NEW.bytes>(d->>'max_total_bytes')::bigint OR NEW.bytes>(d->>'max_frame_bytes')::integer THEN RAISE EXCEPTION 'Paper frozen aggregate frame allowance exhausted';END IF;
 IF NEW.received_at_ns<previous OR NEW.received_at_ns>now_ns OR NEW.received_at_ns<now_ns-5000000000 OR NEW.received_at_ns<(d->>'not_before')::numeric*1000000000 OR NEW.received_at_ns>=(d->>'expires_at')::numeric*1000000000 THEN RAISE EXCEPTION 'Invalid paper capture clock';END IF;
 IF NEW.sequence<>(SELECT coalesce(max(sequence),0)+1 FROM quant.paper_stream_frames WHERE attempt_id=NEW.attempt_id) THEN RAISE EXCEPTION 'Paper frame sequence must be contiguous';END IF;RETURN NEW;
END$$;
CREATE TRIGGER bounded_paper_stream_frame BEFORE INSERT ON quant.paper_stream_frames FOR EACH ROW EXECUTE FUNCTION quant.guard_paper_stream_receipt();
CREATE TRIGGER serialize_paper_stream_ending BEFORE INSERT ON quant.paper_stream_endings FOR EACH ROW EXECUTE FUNCTION quant.guard_paper_stream_receipt();
CREATE TRIGGER serialize_paper_stream_preflight BEFORE INSERT ON quant.paper_stream_preflights FOR EACH ROW EXECUTE FUNCTION quant.guard_paper_stream_receipt();
CREATE FUNCTION quant.guard_paper_stream_link() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE p text;d jsonb;v bigint;n bigint;last_ns bigint;head quant.execution_heads%ROWTYPE;previous jsonb;
BEGIN
 PERFORM quant.paper_stream_principal();PERFORM pg_advisory_xact_lock(71715561298370);PERFORM pg_advisory_xact_lock(71715561298391);
 IF TG_TABLE_NAME='paper_stream_handoffs' THEN
  SELECT record INTO STRICT previous FROM quant.paper_stream_recovery_links WHERE id=NEW.recovery_link_id;
  IF previous->>'plan_id' IS DISTINCT FROM NEW.predecessor_plan_id THEN RAISE EXCEPTION 'Handoff recovery predecessor differs';END IF;
  SELECT definition INTO STRICT d FROM quant.paper_stream_plans WHERE id=NEW.successor_plan_id;
  SELECT lane_id INTO STRICT p FROM quant.paper_stream_plans WHERE id=NEW.predecessor_plan_id;
  IF d->>'predecessor_plan_id' IS DISTINCT FROM NEW.predecessor_plan_id OR d->>'lane_id' IS DISTINCT FROM p OR (d->>'not_before')::numeric*1000000000<(previous->>'last_capture_ns')::numeric THEN RAISE EXCEPTION 'Handoff changes lane or precedes capture';END IF;
  SELECT * INTO STRICT head FROM quant.execution_heads WHERE lane_id=p;
  IF head.version<>(previous->>'recovery_capture_version')::bigint OR head.snapshot_hash IS DISTINCT FROM previous->>'lane_snapshot_hash' OR head.portfolio_snapshot_hash IS DISTINCT FROM previous->>'portfolio_snapshot_hash' THEN RAISE EXCEPTION 'Handoff requires current exact recovered lane/portfolio';END IF;
 ELSE
  SELECT lane_id INTO STRICT p FROM quant.paper_stream_plans WHERE id=NEW.plan_id;
  SELECT * INTO STRICT head FROM quant.execution_heads WHERE lane_id=p;
  SELECT count(*),coalesce(max(received_at_ns),0) INTO n,last_ns FROM quant.paper_stream_frames f JOIN quant.paper_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=NEW.plan_id;
  IF EXISTS(SELECT 1 FROM quant.paper_stream_attempts a WHERE a.plan_id=NEW.plan_id AND NOT EXISTS(SELECT 1 FROM quant.paper_stream_endings e WHERE e.attempt_id=a.id)) THEN RAISE EXCEPTION 'Recovery link requires closed paper capture';END IF;
  IF n=0 OR NEW.record->>'schema' IS DISTINCT FROM 'paper-stream-recovery-link/1' OR NEW.record->>'plan_id' IS DISTINCT FROM NEW.plan_id OR NEW.record->>'recovery_result_hash' IS DISTINCT FROM NEW.recovery_hash OR (NEW.record->>'frame_count')::bigint IS DISTINCT FROM n OR (NEW.record->>'last_capture_ns')::bigint IS DISTINCT FROM last_ns OR (NEW.record->>'recovery_capture_version')::bigint IS DISTINCT FROM head.version OR NEW.record->>'lane_snapshot_hash' IS DISTINCT FROM head.snapshot_hash OR NEW.record->>'portfolio_snapshot_hash' IS DISTINCT FROM head.portfolio_snapshot_hash THEN RAISE EXCEPTION 'Recovery link scope/head/prefix differs';END IF;
  IF NOT EXISTS(SELECT 1 FROM quant.execution_events e WHERE e.lane_id=p AND e.version=head.version AND e.event->>'kind'='capture' AND e.event->>'evidence_kind'='paper_recovery_result' AND e.event->>'digest'=NEW.recovery_hash AND (e.event->>'at')::numeric*1000000000>=last_ns) THEN RAISE EXCEPTION 'Recovery link requires actual subsequent lane result capture';END IF;
 END IF;
 NEW.principal:=session_user;RETURN NEW;
END$$;
CREATE TRIGGER bound_paper_stream_link BEFORE INSERT ON quant.paper_stream_recovery_links FOR EACH ROW EXECUTE FUNCTION quant.guard_paper_stream_link();
CREATE TRIGGER bound_paper_stream_handoff BEFORE INSERT ON quant.paper_stream_handoffs FOR EACH ROW EXECUTE FUNCTION quant.guard_paper_stream_link();
DO $$DECLARE name text;BEGIN FOREACH name IN ARRAY ARRAY['plans','attempts','preflights','frames','endings','recovery_links','handoffs']LOOP
 EXECUTE format('CREATE TRIGGER immutable_paper_stream_%s BEFORE UPDATE OR DELETE ON quant.paper_stream_%s FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation()',name,name);
 EXECUTE format('REVOKE ALL ON quant.paper_stream_%s FROM PUBLIC',name);
END LOOP;END$$;
REVOKE ALL ON FUNCTION quant.guard_paper_stream_plan(),quant.reserve_paper_stream(text,text),quant.guard_paper_stream_receipt(),quant.guard_paper_stream_link() FROM PUBLIC;
