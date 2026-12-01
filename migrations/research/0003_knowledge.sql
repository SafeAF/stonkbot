CREATE TABLE quant.sources(id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),record jsonb NOT NULL,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant.findings(id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),experiment_id text REFERENCES quant.experiments(id),record jsonb NOT NULL,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE INDEX hypothesis_search ON quant.hypotheses USING gin(to_tsvector('simple',mechanism || ' ' || evidence::text));
CREATE INDEX source_search ON quant.sources USING gin(to_tsvector('simple',record::text));
CREATE INDEX finding_search ON quant.findings USING gin(to_tsvector('simple',record::text));
CREATE TRIGGER immutable_source BEFORE UPDATE OR DELETE ON quant.sources FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_finding BEFORE UPDATE OR DELETE ON quant.findings FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
REVOKE ALL ON quant.sources,quant.findings FROM PUBLIC;
