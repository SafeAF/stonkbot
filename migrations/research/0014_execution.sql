-- Single durable broker account lane, referencing the existing portfolio ledger.
CREATE TABLE quant.execution_definitions(
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),
 account_id text NOT NULL UNIQUE CHECK(length(account_id) BETWEEN 1 AND 128),
 portfolio_id text NOT NULL UNIQUE REFERENCES quant.portfolio_definitions(id),
 definition jsonb NOT NULL CHECK(pg_column_size(definition)<=131072),
 initial_portfolio_version bigint NOT NULL,initial_portfolio_hash text NOT NULL CHECK(initial_portfolio_hash ~ '^[0-9a-f]{64}$'),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),actor name NOT NULL DEFAULT session_user
);
CREATE TABLE quant.execution_heads(
 lane_id text PRIMARY KEY REFERENCES quant.execution_definitions(id),version bigint NOT NULL CHECK(version BETWEEN 0 AND 20000),
 snapshot_hash text NOT NULL CHECK(snapshot_hash ~ '^[0-9a-f]{64}$'),snapshot jsonb NOT NULL CHECK(pg_column_size(snapshot)<=67108864),
 portfolio_version bigint NOT NULL,portfolio_snapshot_hash text NOT NULL CHECK(portfolio_snapshot_hash ~ '^[0-9a-f]{64}$'),updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE quant.execution_events(
 lane_id text NOT NULL REFERENCES quant.execution_definitions(id),version bigint NOT NULL CHECK(version BETWEEN 1 AND 20000),
 event_id text NOT NULL CHECK(length(event_id) BETWEEN 1 AND 96),event jsonb NOT NULL CHECK(pg_column_size(event)<=1048576),
 event_hash text NOT NULL CHECK(event_hash ~ '^[0-9a-f]{64}$'),previous_snapshot_hash text NOT NULL CHECK(previous_snapshot_hash ~ '^[0-9a-f]{64}$'),snapshot_hash text NOT NULL CHECK(snapshot_hash ~ '^[0-9a-f]{64}$'),
 portfolio_previous_version bigint NOT NULL,portfolio_version bigint NOT NULL,portfolio_previous_hash text NOT NULL,portfolio_snapshot_hash text NOT NULL,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),actor name NOT NULL DEFAULT session_user,
 PRIMARY KEY(lane_id,version),UNIQUE(lane_id,event_id)
);
CREATE TABLE quant.execution_authority_keys(
 key_id text PRIMARY KEY CHECK(length(key_id) BETWEEN 1 AND 128),public_key_pem text NOT NULL CHECK(length(public_key_pem) BETWEEN 40 AND 4096),
 purposes text[] NOT NULL CHECK(cardinality(purposes) BETWEEN 1 AND 3 AND purposes <@ ARRAY['scientific','operating','capital']::text[]),enabled boolean NOT NULL DEFAULT true,created_at timestamptz NOT NULL DEFAULT clock_timestamp(),actor name NOT NULL DEFAULT session_user
);
CREATE TABLE quant.execution_authority_receipts(
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),kind text NOT NULL CHECK(kind IN('scientific','operating')),
 bundle_id text NOT NULL CHECK(bundle_id ~ '^[0-9a-f]{64}$'),account_id text NOT NULL,environment text NOT NULL CHECK(environment='live'),
 accepted boolean NOT NULL CHECK(accepted),expires_at bigint NOT NULL,detail jsonb NOT NULL CHECK(pg_column_size(detail)<=131072),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(),actor name NOT NULL DEFAULT session_user
);
CREATE TABLE quant.execution_grants(
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),grant_document jsonb NOT NULL CHECK(pg_column_size(grant_document)<=131072),signature_hex text NOT NULL CHECK(signature_hex ~ '^[0-9a-f]{128}$'),
 key_id text NOT NULL REFERENCES quant.execution_authority_keys(key_id),created_at timestamptz NOT NULL DEFAULT clock_timestamp(),actor name NOT NULL DEFAULT session_user
);
CREATE TRIGGER immutable_execution_definition BEFORE UPDATE OR DELETE ON quant.execution_definitions FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_execution_event BEFORE UPDATE OR DELETE ON quant.execution_events FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_execution_grant BEFORE UPDATE OR DELETE ON quant.execution_grants FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_execution_authority_receipt BEFORE UPDATE OR DELETE ON quant.execution_authority_receipts FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE FUNCTION quant.protect_execution_head() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 IF TG_OP='DELETE' OR NEW.lane_id<>OLD.lane_id OR NEW.version<>OLD.version+1 THEN RAISE EXCEPTION 'execution head must advance one event';END IF;
 IF NOT EXISTS(SELECT 1 FROM quant.execution_events e WHERE e.lane_id=NEW.lane_id AND e.version=NEW.version AND e.previous_snapshot_hash=OLD.snapshot_hash AND e.snapshot_hash=NEW.snapshot_hash AND e.portfolio_previous_version=OLD.portfolio_version AND e.portfolio_version=NEW.portfolio_version AND e.portfolio_previous_hash=OLD.portfolio_snapshot_hash AND e.portfolio_snapshot_hash=NEW.portfolio_snapshot_hash) THEN RAISE EXCEPTION 'execution head requires immutable portfolio-bound receipt';END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER protected_execution_head BEFORE UPDATE OR DELETE ON quant.execution_heads FOR EACH ROW EXECUTE FUNCTION quant.protect_execution_head();
REVOKE ALL ON quant.execution_definitions,quant.execution_heads,quant.execution_events,quant.execution_authority_keys,quant.execution_authority_receipts,quant.execution_grants FROM PUBLIC;
REVOKE ALL ON FUNCTION quant.protect_execution_head() FROM PUBLIC;

CREATE FUNCTION quant.protect_execution_authority_key() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 IF TG_OP='DELETE' OR NEW.key_id<>OLD.key_id OR NEW.public_key_pem<>OLD.public_key_pem OR NEW.purposes<>OLD.purposes OR (NOT OLD.enabled AND NEW.enabled) THEN RAISE EXCEPTION 'authority key content immutable; revocation irreversible';END IF;
 RETURN NEW;
END $$;
CREATE TRIGGER protected_execution_authority_key BEFORE UPDATE OR DELETE ON quant.execution_authority_keys FOR EACH ROW EXECUTE FUNCTION quant.protect_execution_authority_key();
REVOKE ALL ON FUNCTION quant.protect_execution_authority_key() FROM PUBLIC;
