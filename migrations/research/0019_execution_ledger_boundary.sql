-- Once a portfolio is attached to a broker lane, only the broker capability
-- may inspect or append its authoritative ledger. Research retains its own
-- internal-paper portfolios and the curated, nonfinancial execution read model.
CREATE FUNCTION quant.execution_portfolio_access(p_id text)RETURNS boolean LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
 SELECT session_user IN('kerrco_admin','kerrco_broker')OR(session_user='kerrco_research'AND NOT EXISTS(SELECT 1 FROM quant.execution_definitions WHERE portfolio_id=p_id))
$$;
REVOKE ALL ON FUNCTION quant.execution_portfolio_access(text)FROM PUBLIC;
ALTER TABLE quant.portfolio_definitions ENABLE ROW LEVEL SECURITY;
ALTER TABLE quant.portfolio_heads ENABLE ROW LEVEL SECURITY;
ALTER TABLE quant.portfolio_events ENABLE ROW LEVEL SECURITY;
CREATE POLICY portfolio_definition_capability ON quant.portfolio_definitions FOR ALL TO PUBLIC USING(quant.execution_portfolio_access(id))WITH CHECK(quant.execution_portfolio_access(id));
CREATE POLICY portfolio_head_capability ON quant.portfolio_heads FOR ALL TO PUBLIC USING(quant.execution_portfolio_access(portfolio_id))WITH CHECK(quant.execution_portfolio_access(portfolio_id));
CREATE POLICY portfolio_event_capability ON quant.portfolio_events FOR ALL TO PUBLIC USING(quant.execution_portfolio_access(portfolio_id))WITH CHECK(quant.execution_portfolio_access(portfolio_id));
CREATE FUNCTION quant.guard_execution_ledger()RETURNS trigger LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE p text;BEGIN
 p:=CASE WHEN TG_TABLE_NAME='portfolio_definitions'THEN to_jsonb(NEW)->>'id' ELSE to_jsonb(NEW)->>'portfolio_id' END;
 IF NOT quant.execution_portfolio_access(p)THEN RAISE EXCEPTION 'execution-linked ledger requires broker capability';END IF;RETURN NEW;
END$$;
REVOKE ALL ON FUNCTION quant.guard_execution_ledger()FROM PUBLIC;
CREATE TRIGGER execution_definition_boundary BEFORE INSERT ON quant.portfolio_definitions FOR EACH ROW EXECUTE FUNCTION quant.guard_execution_ledger();
CREATE TRIGGER execution_head_boundary BEFORE INSERT OR UPDATE ON quant.portfolio_heads FOR EACH ROW EXECUTE FUNCTION quant.guard_execution_ledger();
CREATE TRIGGER execution_event_boundary BEFORE INSERT ON quant.portfolio_events FOR EACH ROW EXECUTE FUNCTION quant.guard_execution_ledger();
-- Owner-executed public views explicitly filter linked ledgers too.
CREATE OR REPLACE VIEW quant_public.portfolios WITH(security_barrier=true) AS
SELECT h.portfolio_id AS id,h.updated_at,jsonb_build_object(
  'id',h.portfolio_id,'name',d.definition->>'name','version',h.version,
  'snapshot_hash',h.snapshot_hash,'updated_at',h.updated_at,
  'environment',h.snapshot->>'environment','halted',h.snapshot->'halted',
  'aggregate',(h.snapshot->'aggregate')-'journals',
  'sleeves',h.snapshot->'sleeves','orders',h.snapshot->'orders',
  'targets',h.snapshot->'targets','policy',h.snapshot->'policy',
  'latest_fills',COALESCE((SELECT jsonb_agg(f.value ORDER BY f.ordinality DESC)
    FROM (SELECT value,ordinality FROM jsonb_array_elements(h.snapshot->'fills')
      WITH ORDINALITY ORDER BY ordinality DESC LIMIT 100) f),'[]'::jsonb),
  'fill_count',jsonb_array_length(h.snapshot->'fills'),
  'journal_count',jsonb_array_length(h.snapshot->'journals'),
  'qualified',false,'live_eligible',false
) AS record FROM quant.portfolio_heads h
JOIN quant.portfolio_definitions d ON d.id=h.portfolio_id
WHERE NOT EXISTS(SELECT 1 FROM quant.execution_definitions e WHERE e.portfolio_id=d.id);
