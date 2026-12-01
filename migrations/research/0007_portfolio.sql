-- Durable internal-paper portfolios. Immutable definitions and event receipts;
-- the mutable head is only a rebuildable, versioned projection.
CREATE TABLE quant.portfolio_definitions (
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),
 definition jsonb NOT NULL CHECK(pg_column_size(definition)<=16384),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 actor name NOT NULL DEFAULT session_user
);
CREATE TABLE quant.portfolio_heads (
 portfolio_id text PRIMARY KEY REFERENCES quant.portfolio_definitions(id),
 version bigint NOT NULL CHECK(version BETWEEN 0 AND 20000),
 snapshot_hash text NOT NULL CHECK(snapshot_hash ~ '^[0-9a-f]{64}$'),
 snapshot jsonb NOT NULL CHECK(pg_column_size(snapshot)<=67108864),
 updated_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 CHECK((snapshot->>'environment'='internal_paper' AND snapshot->>'qualified'='false' AND snapshot->>'live_eligible'='false') IS TRUE)
);
CREATE TABLE quant.portfolio_events (
 portfolio_id text NOT NULL REFERENCES quant.portfolio_definitions(id),
 version bigint NOT NULL CHECK(version BETWEEN 1 AND 20000),
 event_id text NOT NULL CHECK(length(event_id) BETWEEN 1 AND 128),
 event jsonb NOT NULL CHECK(pg_column_size(event)<=1048576),
 event_hash text NOT NULL CHECK(event_hash ~ '^[0-9a-f]{64}$'),
 previous_snapshot_hash text NOT NULL CHECK(previous_snapshot_hash ~ '^[0-9a-f]{64}$'),
 snapshot_hash text NOT NULL CHECK(snapshot_hash ~ '^[0-9a-f]{64}$'),
 receipt_id text NOT NULL UNIQUE CHECK(receipt_id ~ '^[0-9a-f]{64}$'),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
 actor name NOT NULL DEFAULT session_user,
 PRIMARY KEY(portfolio_id,version), UNIQUE(portfolio_id,event_id)
);
CREATE TRIGGER immutable_portfolio_definition BEFORE UPDATE OR DELETE ON quant.portfolio_definitions FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_portfolio_event BEFORE UPDATE OR DELETE ON quant.portfolio_events FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE FUNCTION quant.protect_portfolio_head() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 IF TG_OP='DELETE' OR NEW.portfolio_id<>OLD.portfolio_id OR NEW.version<>OLD.version+1 THEN RAISE EXCEPTION 'portfolio head must advance exactly one event'; END IF;
 IF NOT EXISTS(SELECT 1 FROM quant.portfolio_events e WHERE e.portfolio_id=NEW.portfolio_id AND e.version=NEW.version AND e.previous_snapshot_hash=OLD.snapshot_hash AND e.snapshot_hash=NEW.snapshot_hash) THEN RAISE EXCEPTION 'portfolio head requires matching immutable event receipt';END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER protected_portfolio_head BEFORE UPDATE OR DELETE ON quant.portfolio_heads FOR EACH ROW EXECUTE FUNCTION quant.protect_portfolio_head();
REVOKE ALL ON quant.portfolio_definitions,quant.portfolio_heads,quant.portfolio_events FROM PUBLIC;
REVOKE ALL ON FUNCTION quant.protect_portfolio_head() FROM PUBLIC;
