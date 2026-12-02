-- Monetary ceilings must survive direct SQL from the research principal.
ALTER TABLE quant.budget_accounts ENABLE ROW LEVEL SECURITY;
ALTER TABLE quant.budget_reservations ENABLE ROW LEVEL SECURITY;
CREATE POLICY budget_account_capability ON quant.budget_accounts FOR ALL TO PUBLIC USING(
 (id NOT LIKE 'model:%' AND session_user<>'kerrco_model') OR
 (id LIKE 'model:%' AND session_user IN('kerrco_model','kerrco_validation_operator','kerrco_admin'))
)WITH CHECK(
 (id NOT LIKE 'model:%' AND session_user<>'kerrco_model') OR
 (id LIKE 'model:%' AND session_user IN('kerrco_model','kerrco_validation_operator','kerrco_admin'))
);
CREATE POLICY budget_reservation_capability ON quant.budget_reservations FOR ALL TO PUBLIC USING(
 (budget_id NOT LIKE 'model:%' AND session_user<>'kerrco_model') OR
 (budget_id LIKE 'model:%' AND session_user IN('kerrco_model','kerrco_validation_operator','kerrco_admin'))
)WITH CHECK(
 (budget_id NOT LIKE 'model:%' AND session_user<>'kerrco_model') OR
 (budget_id LIKE 'model:%' AND session_user IN('kerrco_model','kerrco_validation_operator','kerrco_admin'))
);
CREATE FUNCTION quant.protect_model_budget()RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF OLD.id LIKE 'model:%' OR NEW.id LIKE 'model:%' THEN
  IF OLD.id<>NEW.id OR NEW.spent_microusd<OLD.spent_microusd THEN RAISE EXCEPTION 'model budget identity and spent amount cannot rewind';END IF;
 END IF;RETURN NEW;
END$$;
CREATE TRIGGER protect_model_budget BEFORE UPDATE ON quant.budget_accounts FOR EACH ROW EXECUTE FUNCTION quant.protect_model_budget();
CREATE FUNCTION quant.protect_model_reservation()RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
 IF OLD.budget_id LIKE 'model:%' OR NEW.budget_id LIKE 'model:%' THEN
  IF NEW.id<>OLD.id OR NEW.budget_id<>OLD.budget_id OR NEW.amount_microusd<>OLD.amount_microusd
   OR(OLD.state IN('unknown','settled')AND(NEW.state<>OLD.state OR NEW.actual_microusd IS DISTINCT FROM OLD.actual_microusd))THEN
   RAISE EXCEPTION 'model reservation identity and unknown/settled consumption are irreversible';
  END IF;
 END IF;RETURN NEW;
END$$;
CREATE TRIGGER protect_model_reservation BEFORE UPDATE ON quant.budget_reservations FOR EACH ROW EXECUTE FUNCTION quant.protect_model_reservation();
CREATE FUNCTION quant.check_model_budget_conservation()RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE b text;a quant.budget_accounts%ROWTYPE;reserved numeric;spent numeric;
BEGIN
 b:=CASE WHEN TG_TABLE_NAME='budget_accounts' THEN to_jsonb(NEW)->>'id' ELSE to_jsonb(NEW)->>'budget_id' END;
 IF b NOT LIKE 'model:%'THEN RETURN NULL;END IF;
 SELECT *INTO a FROM quant.budget_accounts WHERE id=b;
 SELECT COALESCE(sum(amount_microusd)FILTER(WHERE state IN('active','unknown')),0),COALESCE(sum(actual_microusd)FILTER(WHERE state='settled'),0)INTO reserved,spent FROM quant.budget_reservations WHERE budget_id=b;
 IF a.id IS NULL OR a.reserved_microusd<>reserved OR a.spent_microusd<>spent THEN RAISE EXCEPTION 'model monetary balances must equal retained reservation history';END IF;
 RETURN NULL;
END$$;
CREATE CONSTRAINT TRIGGER conserve_model_accounts AFTER INSERT OR UPDATE ON quant.budget_accounts DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION quant.check_model_budget_conservation();
CREATE CONSTRAINT TRIGGER conserve_model_reservations AFTER INSERT OR UPDATE ON quant.budget_reservations DEFERRABLE INITIALLY DEFERRED FOR EACH ROW EXECUTE FUNCTION quant.check_model_budget_conservation();
REVOKE ALL ON FUNCTION quant.protect_model_budget(),quant.protect_model_reservation(),quant.check_model_budget_conservation()FROM PUBLIC;
CREATE VIEW quant_public.ai_sources WITH(security_barrier=true)AS
 SELECT id,record,created_at FROM quant.sources WHERE
 record#>>'{license,ai_use_permitted}'='true'AND record#>>'{license,storage_permitted}'='true'AND record#>>'{license,research_permitted}'='true'
 AND CASE WHEN record#>>'{license,expires_at}'IS NULL THEN true
 WHEN jsonb_typeof(record#>'{license,expires_at}')='number'AND record#>>'{license,expires_at}'~'^[0-9]{1,19}$'
 THEN(record#>>'{license,expires_at}')::numeric>extract(epoch FROM clock_timestamp())ELSE false END;
