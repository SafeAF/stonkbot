-- Serialize dispatch authorization with acknowledged stops, trust revocation and
-- data restrictions. The committed BeginSend marker is the point of no return.
-- A request already authorized at that marker remains potentially sent; there
-- is no fictitious atomic rollback of an external network side effect.
CREATE FUNCTION quant.execution_dispatch_gate() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 PERFORM pg_advisory_xact_lock(71715561298370);
 RETURN NEW;
END $$;
CREATE TRIGGER execution_event_dispatch_gate BEFORE INSERT ON quant.execution_events FOR EACH ROW EXECUTE FUNCTION quant.execution_dispatch_gate();
CREATE TRIGGER execution_key_dispatch_gate BEFORE INSERT OR UPDATE ON quant.execution_authority_keys FOR EACH ROW EXECUTE FUNCTION quant.execution_dispatch_gate();
CREATE TRIGGER data_restriction_dispatch_gate BEFORE INSERT ON quant.data_restrictions FOR EACH ROW EXECUTE FUNCTION quant.execution_dispatch_gate();
CREATE TRIGGER data_resolution_dispatch_gate BEFORE INSERT ON quant.restriction_resolutions FOR EACH ROW EXECUTE FUNCTION quant.execution_dispatch_gate();
REVOKE ALL ON FUNCTION quant.execution_dispatch_gate() FROM PUBLIC;
