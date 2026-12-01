CREATE VIEW quant_public.acquisitions WITH(security_barrier=true) AS
SELECT a.id,a.created_at,jsonb_build_object(
  'id',a.id,'state',a.state,'provider',a.request->>'provider',
  'symbols',a.request->'symbols','start_date',a.request->>'start_date',
  'end_date',a.request->>'end_date','frequency',a.request->>'frequency',
  'entitlement',a.request->'entitlement','limits',a.request->'limits',
  'phase',a.cursor->>'phase','symbol_index',a.cursor->'symbol_index',
  'requests_used',a.requests_used,'bytes_received',a.bytes_received,
  'output_hash',a.output_hash,'failure',a.failure,
  'created_at',a.created_at,'updated_at',a.updated_at,
  'qualified',false,'pages',COALESCE((
    SELECT jsonb_agg(jsonb_build_object(
      'request_ordinal',p.request_ordinal,'phase',p.cursor_in->>'phase',
      'raw_hash',p.raw_hash,'status',p.status,'bytes',p.bytes,
      'received_at',p.received_at,'accepted',p.accepted
    )ORDER BY p.request_ordinal)
    FROM quant.acquisition_pages p WHERE p.acquisition_id=a.id
  ),'[]'::jsonb)
) AS record FROM quant.acquisitions a;

-- The web role receives bounded operating state, not journal bodies or access
-- to protected validation artifacts. All amounts remain exact micro-unit text.
CREATE VIEW quant_public.portfolios WITH(security_barrier=true) AS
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
JOIN quant.portfolio_definitions d ON d.id=h.portfolio_id;
REVOKE ALL ON quant_public.acquisitions,quant_public.portfolios FROM PUBLIC;
