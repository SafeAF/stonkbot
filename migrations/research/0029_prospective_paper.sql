-- Prospective internal modeling only. Existing portfolio events remain the
-- sole money ledger. No order submission or scientific acceptance authority.
CREATE TABLE quant.prospective_plans (
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),
 stream_plan_id text NOT NULL REFERENCES quant.market_stream_plans(id),
 portfolio_id text NOT NULL UNIQUE REFERENCES quant.portfolio_definitions(id),
 definition jsonb NOT NULL CHECK(octet_length(definition::text)<=262144)
 CHECK(definition->>'schema' IS NOT DISTINCT FROM 'prospective-paper-session/1')
 CHECK(definition->>'stream_plan_id' IS NOT DISTINCT FROM stream_plan_id)
 CHECK(definition->>'portfolio_id' IS NOT DISTINCT FROM portfolio_id)
 CHECK(definition->>'build_hash' IS NOT NULL AND definition->>'build_hash' ~ '^[0-9a-f]{64}$'),
 principal text NOT NULL DEFAULT session_user,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE quant.prospective_ticks (
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),
 plan_id text NOT NULL REFERENCES quant.prospective_plans(id),
 ordinal integer NOT NULL CHECK(ordinal BETWEEN 1 AND 100),
 tick jsonb NOT NULL CHECK(octet_length(tick::text)<=8388608)
 CHECK(tick->>'schema' IS NOT DISTINCT FROM 'prospective-paper-tick/1')
 CHECK(tick->>'plan_id' IS NOT DISTINCT FROM plan_id)
 CHECK((tick->>'ordinal')::integer IS NOT DISTINCT FROM ordinal)
 CHECK(tick->>'report_hash' IS NOT NULL AND tick->>'report_hash' ~ '^[0-9a-f]{64}$')
 CHECK(tick->>'portfolio_snapshot_hash' IS NOT NULL AND tick->>'portfolio_snapshot_hash' ~ '^[0-9a-f]{64}$'),
 principal text NOT NULL DEFAULT session_user,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 UNIQUE(plan_id,ordinal)
);
CREATE TABLE quant.prospective_endings (
 plan_id text PRIMARY KEY REFERENCES quant.prospective_plans(id),
 reason text NOT NULL CHECK(reason IN('operator_stopped','expired','tick_allowance_exhausted')),
 principal text NOT NULL DEFAULT session_user,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_prospective_plans BEFORE UPDATE OR DELETE ON quant.prospective_plans FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_prospective_ticks BEFORE UPDATE OR DELETE ON quant.prospective_ticks FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_prospective_endings BEFORE UPDATE OR DELETE ON quant.prospective_endings FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
REVOKE ALL ON quant.prospective_plans,quant.prospective_ticks,quant.prospective_endings FROM PUBLIC;
CREATE FUNCTION quant.guard_prospective() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE d jsonb; old jsonb; expected jsonb; t bigint; previous bigint; now_ns bigint; frames integer; slot bigint;
BEGIN
 IF session_user NOT IN('kerrco_admin','kerrco_research') THEN RAISE EXCEPTION 'Research internal model authority required'; END IF;
 NEW.principal:=session_user; NEW.created_at:=clock_timestamp();
 now_ns:=(extract(epoch FROM clock_timestamp())*1000000000)::bigint;
 IF TG_TABLE_NAME='prospective_plans' THEN
  PERFORM pg_advisory_xact_lock(71715561298370);
  d:=NEW.definition;
  IF jsonb_typeof(d->'paper') IS DISTINCT FROM 'object' OR jsonb_typeof(d->'paper'->'decisions') IS DISTINCT FROM 'array'
   OR d->'paper'->>'registered_at' IS NULL OR d->>'maximum_processing_seconds' IS NULL
   OR d->'paper'->>'expires_at' IS NULL OR d->'paper'->>'maximum_look_delay_seconds' IS NULL
   OR (d->'paper'->>'expires_at')::bigint<=now_ns/1000000000
   OR (d->'paper'->>'maximum_look_delay_seconds')::integer NOT BETWEEN 0 AND 300
  THEN RAISE EXCEPTION 'Prospective plan required clock and bound fields'; END IF;
  IF abs(now_ns/1000000000-(d->'paper'->>'registered_at')::bigint)>5
   OR jsonb_array_length(d->'paper'->'decisions') NOT BETWEEN 1 AND 100
   OR (d->>'maximum_processing_seconds')::integer NOT BETWEEN 1 AND 30
   OR EXISTS(SELECT 1 FROM jsonb_array_elements_text(d->'paper'->'decisions') v WHERE v::bigint<=now_ns/1000000000)
   OR EXISTS(SELECT 1 FROM quant.execution_definitions WHERE portfolio_id=NEW.portfolio_id)
   OR EXISTS(SELECT 1 FROM quant.portfolio_heads WHERE portfolio_id=NEW.portfolio_id AND version<>0)
  THEN RAISE EXCEPTION 'Prospective plan must precede decisions with an empty unlinked ledger'; END IF;
  RETURN NEW;
 END IF;
 PERFORM pg_advisory_xact_lock(hashtextextended(NEW.plan_id,729292));
 SELECT definition INTO STRICT d FROM quant.prospective_plans WHERE id=NEW.plan_id;
 IF EXISTS(SELECT 1 FROM quant.prospective_endings WHERE plan_id=NEW.plan_id) THEN RAISE EXCEPTION 'Prospective model already stopped'; END IF;
 IF TG_TABLE_NAME='prospective_endings' THEN RETURN NEW; END IF;
 IF d->'stream_definition'->'license'->>'expires_at' IS NULL OR d->'calendar'->'license'->>'expires_at' IS NULL
  OR (d->'stream_definition'->'license'->>'expires_at')::bigint<=now_ns/1000000000
  OR (d->'calendar'->'license'->>'expires_at')::bigint<=now_ns/1000000000
 THEN RAISE EXCEPTION 'Prospective source/calendar rights expired'; END IF;
 SELECT tick INTO old FROM quant.prospective_ticks WHERE plan_id=NEW.plan_id ORDER BY ordinal DESC LIMIT 1;
 IF NEW.ordinal<>coalesce((old->>'ordinal')::integer,0)+1 OR
  NEW.tick->>'previous_tick_id' IS DISTINCT FROM (SELECT id FROM quant.prospective_ticks WHERE plan_id=NEW.plan_id ORDER BY ordinal DESC LIMIT 1)
 THEN RAISE EXCEPTION 'Prospective tick must extend exact durable predecessor'; END IF;
 IF NEW.tick->>'at_ns' IS NULL OR NEW.tick->>'observation_prefix_len' IS NULL OR NEW.tick->>'portfolio_version' IS NULL THEN RAISE EXCEPTION 'Prospective tick required clock and ledger fields'; END IF;
 t:=(NEW.tick->>'at_ns')::bigint; previous:=coalesce((old->>'at_ns')::bigint/1000000000,(d->'paper'->>'registered_at')::bigint);
 IF t/1000000000<=previous OR t>now_ns OR now_ns-t>(d->>'maximum_processing_seconds')::bigint*1000000000
  OR (NEW.tick->>'observation_prefix_len')::bigint NOT BETWEEN coalesce((old->>'observation_prefix_len')::bigint,0) AND 10000
  OR (NEW.tick->>'portfolio_version')::bigint NOT BETWEEN 0 AND 5000
 THEN RAISE EXCEPTION 'Prospective tick clock, processing or resource bound'; END IF;
 -- A computation finishing after its frozen on-time allowance rolls back; a
 -- later fresh tick must record the missed look instead of backdating it.
 FOR slot IN SELECT v::bigint FROM jsonb_array_elements_text(d->'paper'->'decisions') v LOOP
  IF slot>previous AND slot<=t/1000000000 AND t/1000000000<=slot+(d->'paper'->>'maximum_look_delay_seconds')::bigint
   AND now_ns/1000000000>slot+(d->'paper'->>'maximum_look_delay_seconds')::bigint
  THEN RAISE EXCEPTION 'Prospective decision processing deadline elapsed'; END IF;
 END LOOP;
 IF NOT EXISTS(SELECT 1 FROM quant.portfolio_heads WHERE portfolio_id=d->>'portfolio_id' AND version=(NEW.tick->>'portfolio_version')::bigint AND snapshot_hash=NEW.tick->>'portfolio_snapshot_hash') THEN RAISE EXCEPTION 'Prospective tick must match atomic existing-ledger head'; END IF;
 IF jsonb_typeof(NEW.tick->'frames') IS DISTINCT FROM 'array' THEN RAISE EXCEPTION 'Prospective source prefix required'; END IF;
 frames:=jsonb_array_length(NEW.tick->'frames');
 IF frames>10000 OR frames<coalesce(jsonb_array_length(old->'frames'),0) THEN RAISE EXCEPTION 'Prospective source prefix bound'; END IF;
 SELECT coalesce(jsonb_agg(to_jsonb(f) ORDER BY f.ordinal,f.sequence),'[]'::jsonb) INTO expected FROM (
  SELECT a.id attempt_id,a.ordinal,f.sequence,f.received_at_ns,f.raw_hash,f.bytes,f.normalized_hash,f.observations,f.disposition
  FROM quant.market_stream_frames f JOIN quant.market_stream_attempts a ON a.id=f.attempt_id WHERE a.plan_id=d->>'stream_plan_id' ORDER BY a.ordinal,f.sequence LIMIT frames
 ) f;
 IF NEW.tick->'frames'<>expected OR
  EXISTS(SELECT 1 FROM jsonb_array_elements(NEW.tick->'frames') f WHERE (f->>'received_at_ns')::bigint>t) OR
  (SELECT coalesce(sum((f->>'observations')::integer),0) FROM jsonb_array_elements(NEW.tick->'frames') f)<>(NEW.tick->>'observation_prefix_len')::bigint OR
  EXISTS(SELECT 1 FROM jsonb_array_elements(old->'frames') WITH ORDINALITY f(v,n) WHERE v IS DISTINCT FROM (NEW.tick->'frames'->(n::integer-1)))
 THEN RAISE EXCEPTION 'Prospective source receipt prefix differs'; END IF;
 RETURN NEW;
END$$;
REVOKE ALL ON FUNCTION quant.guard_prospective() FROM PUBLIC;
CREATE TRIGGER guard_prospective_plan BEFORE INSERT ON quant.prospective_plans FOR EACH ROW EXECUTE FUNCTION quant.guard_prospective();
CREATE TRIGGER guard_prospective_tick BEFORE INSERT ON quant.prospective_ticks FOR EACH ROW EXECUTE FUNCTION quant.guard_prospective();
CREATE TRIGGER guard_prospective_ending BEFORE INSERT ON quant.prospective_endings FOR EACH ROW EXECUTE FUNCTION quant.guard_prospective();
-- These hypothetical portfolios cannot be promoted into a broker lane or
-- exposed to broker credentials through the pre-existing financial RLS path.
CREATE OR REPLACE FUNCTION quant.execution_portfolio_access(p_id text)RETURNS boolean LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
 SELECT session_user='kerrco_admin'
 OR(session_user='kerrco_broker' AND NOT EXISTS(SELECT 1 FROM quant.prospective_plans WHERE portfolio_id=p_id))
 OR(session_user='kerrco_validation_operator'AND EXISTS(SELECT 1 FROM quant.execution_definitions WHERE portfolio_id=p_id))
 OR(session_user='kerrco_research' AND NOT EXISTS(SELECT 1 FROM quant.execution_definitions WHERE portfolio_id=p_id)
 AND NOT EXISTS(SELECT 1 FROM quant.portfolio_definitions WHERE id=p_id AND actor='kerrco_broker'))
$$;
CREATE FUNCTION quant.reject_prospective_execution() RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
BEGIN PERFORM pg_advisory_xact_lock(71715561298370); IF EXISTS(SELECT 1 FROM quant.prospective_plans WHERE portfolio_id=NEW.portfolio_id) THEN RAISE EXCEPTION 'Prospective model portfolios have no broker authority'; END IF; RETURN NEW; END$$;
REVOKE ALL ON FUNCTION quant.reject_prospective_execution() FROM PUBLIC;
CREATE TRIGGER reject_prospective_execution BEFORE INSERT ON quant.execution_definitions FOR EACH ROW EXECUTE FUNCTION quant.reject_prospective_execution();
