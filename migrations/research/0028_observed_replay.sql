-- Retrospective causal replay metadata only. These records confer no broker,
-- scientific acceptance, holdings or model-readable source authority.
CREATE TABLE quant.observed_replay_plans (
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),
 stream_plan_id text NOT NULL REFERENCES quant.market_stream_plans(id),
 definition jsonb NOT NULL CHECK(octet_length(definition::text)<=8388608)
 CHECK(definition->>'schema' IS NOT DISTINCT FROM 'observed-replay-freeze/1')
 CHECK(definition->>'stream_plan_id' IS NOT DISTINCT FROM stream_plan_id)
 CHECK(definition->>'build_hash' IS NOT NULL AND definition->>'build_hash' ~ '^[0-9a-f]{64}$'),
 principal text NOT NULL DEFAULT session_user,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE quant.observed_replay_results (
 plan_id text PRIMARY KEY REFERENCES quant.observed_replay_plans(id),
 result_hash text NOT NULL CHECK(result_hash ~ '^[0-9a-f]{64}$'),
 timeline_hash text NOT NULL CHECK(timeline_hash ~ '^[0-9a-f]{64}$'),
 build_hash text NOT NULL CHECK(build_hash ~ '^[0-9a-f]{64}$'),
 decisions integer NOT NULL CHECK(decisions BETWEEN 1 AND 1000),
 ready integer NOT NULL CHECK(ready BETWEEN 0 AND decisions),
 blocked integer NOT NULL CHECK(blocked=decisions-ready),
 principal text NOT NULL DEFAULT session_user,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_observed_replay_plans BEFORE UPDATE OR DELETE ON quant.observed_replay_plans FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_observed_replay_results BEFORE UPDATE OR DELETE ON quant.observed_replay_results FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE FUNCTION quant.stamp_observed_replay_principal() RETURNS trigger
LANGUAGE plpgsql SET search_path=pg_catalog,quant AS $$
BEGIN NEW.principal:=session_user; RETURN NEW; END$$;
REVOKE ALL ON FUNCTION quant.stamp_observed_replay_principal() FROM PUBLIC;
CREATE TRIGGER stamp_observed_replay_plan BEFORE INSERT ON quant.observed_replay_plans FOR EACH ROW EXECUTE FUNCTION quant.stamp_observed_replay_principal();
CREATE TRIGGER stamp_observed_replay_result BEFORE INSERT ON quant.observed_replay_results FOR EACH ROW EXECUTE FUNCTION quant.stamp_observed_replay_principal();
REVOKE ALL ON quant.observed_replay_plans,quant.observed_replay_results FROM PUBLIC;
