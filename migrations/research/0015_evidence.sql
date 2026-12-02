-- Exploratory evidence is immutable and carries no scientific/capital authority.
CREATE TABLE quant.evidence_artifacts (
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'), kind text NOT NULL,
 payload jsonb NOT NULL CHECK(pg_column_size(payload)<=16777216)
 CHECK(payload->>'schema' IS NOT DISTINCT FROM 'research-evidence-artifact/1' AND payload->>'qualified' IS NOT DISTINCT FROM 'false' AND payload->>'live_eligible' IS NOT DISTINCT FROM 'false'),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_evidence_artifacts BEFORE UPDATE OR DELETE ON quant.evidence_artifacts FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TABLE quant.evidence_calibration_plans (
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'), payload jsonb NOT NULL CHECK(pg_column_size(payload)<=1048576),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_evidence_calibration_plans BEFORE UPDATE OR DELETE ON quant.evidence_calibration_plans FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TABLE quant.evidence_world_reservations (
 world_id text PRIMARY KEY CHECK(world_id ~ '^[0-9a-f]{64}$'),plan_id text NOT NULL REFERENCES quant.evidence_calibration_plans(id),
 split text NOT NULL CHECK(split IN ('calibration','final')),created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_evidence_world_reservations BEFORE UPDATE OR DELETE ON quant.evidence_world_reservations FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TABLE quant.evidence_calibration_executions (
 plan_id text PRIMARY KEY REFERENCES quant.evidence_calibration_plans(id),started_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_evidence_calibration_executions BEFORE UPDATE OR DELETE ON quant.evidence_calibration_executions FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TABLE quant.evidence_calibration_reports (
 plan_id text PRIMARY KEY REFERENCES quant.evidence_calibration_executions(plan_id),artifact_id text NOT NULL REFERENCES quant.evidence_artifacts(id),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_evidence_calibration_reports BEFORE UPDATE OR DELETE ON quant.evidence_calibration_reports FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TABLE quant.evidence_monitor_plans (
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),payload jsonb NOT NULL CHECK(pg_column_size(payload)<=1048576),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),CHECK(payload->>'schema'='prospective-monitor-plan/1')
);
CREATE TRIGGER immutable_evidence_monitor_plans BEFORE UPDATE OR DELETE ON quant.evidence_monitor_plans FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TABLE quant.evidence_monitor_events (
 plan_id text NOT NULL REFERENCES quant.evidence_monitor_plans(id), sequence bigint NOT NULL CHECK(sequence>0),
 event_id text NOT NULL CHECK(event_id ~ '^[0-9a-f]{64}$'),payload jsonb NOT NULL CHECK(pg_column_size(payload)<=8388608),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),PRIMARY KEY(plan_id,sequence),UNIQUE(plan_id,event_id)
);
CREATE TRIGGER immutable_evidence_monitor_events BEFORE UPDATE OR DELETE ON quant.evidence_monitor_events FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
REVOKE ALL ON quant.evidence_artifacts,quant.evidence_calibration_plans,quant.evidence_world_reservations,quant.evidence_calibration_executions,quant.evidence_calibration_reports,quant.evidence_monitor_plans,quant.evidence_monitor_events FROM PUBLIC;
-- Every fixed external request consumes one local request allowance before I/O;
-- failures, body-limit errors and process crashes retain the receipt.
CREATE TABLE quant.evidence_source_requests (
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),provider text NOT NULL CHECK(provider IN ('sec_submissions','bls_timeseries')),
 request jsonb NOT NULL CHECK(pg_column_size(request)<=65536),created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_evidence_source_requests BEFORE UPDATE OR DELETE ON quant.evidence_source_requests FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
REVOKE ALL ON quant.evidence_source_requests FROM PUBLIC;
