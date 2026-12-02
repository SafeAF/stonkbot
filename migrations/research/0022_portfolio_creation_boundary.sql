-- Keep broker-owned ledger state private even before a lane is attached.
-- Actor identity comes from authentication, never a supplied INSERT column.
CREATE TRIGGER authenticated_portfolio_actor BEFORE INSERT ON quant.portfolio_definitions FOR EACH ROW EXECUTE FUNCTION quant.governance_actor();
CREATE OR REPLACE FUNCTION quant.execution_portfolio_access(p_id text)RETURNS boolean LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
 SELECT session_user IN('kerrco_admin','kerrco_broker')OR(session_user='kerrco_research'
 AND NOT EXISTS(SELECT 1 FROM quant.execution_definitions WHERE portfolio_id=p_id)
 AND NOT EXISTS(SELECT 1 FROM quant.portfolio_definitions WHERE id=p_id AND actor='kerrco_broker'))
$$;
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
WHERE d.actor<>'kerrco_broker'AND NOT EXISTS(SELECT 1 FROM quant.execution_definitions e WHERE e.portfolio_id=d.id);
