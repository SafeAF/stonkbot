-- Explicit read-only metadata projections. No raw sources/model content, broker
-- account identifiers, balances, signing keys, signatures or authority documents.
CREATE VIEW quant_public.program_campaigns WITH(security_barrier=true)AS
 SELECT id,created_at,jsonb_build_object('id',id,'created_at',created_at,'state',state,
 'question',left(definition#>>'{plan,question}',256),'mode',definition#>>'{plan,mode}',
 'trials_reserved',trial_slots_reserved,'attempt_slots_reserved',job_attempt_slots_reserved,
 'outcome',report->>'outcome','report_hash',report->>'report_hash','qualified',false,'live_eligible',false)AS record FROM quant.research_campaigns;
CREATE VIEW quant_public.program_schedules WITH(security_barrier=true)AS
 SELECT campaign_id AS id,not_before AS created_at,jsonb_build_object('id',campaign_id,'state',state,'not_before',not_before,'deadline',deadline,
 'attempts',attempts,'max_attempts',max_attempts,'fence',fence,'cancellation_revision',cancellation_revision,
 'lease_active',state='running'AND lease_until>clock_timestamp(),'max_pending_jobs',max_pending_jobs,'max_store_bytes',max_store_bytes)AS record FROM quant.research_schedules;
CREATE VIEW quant_public.program_model_calls WITH(security_barrier=true)AS
 SELECT id,created_at,jsonb_build_object('id',id,'created_at',created_at,'provider',definition->>'provider','requested_model',definition->>'model',
 'state',state,'reserved_microusd',reserved_microusd,'estimated_actual_microusd',actual_microusd,'disposition',response->>'outcome',
 'response_hash',response->>'raw_response_hash','proposal_hash',response->>'proposal_hash','quality_measured',false,
 'qualified',false,'live_eligible',false)AS record FROM quant.research_model_calls;
CREATE VIEW quant_public.program_model_budgets WITH(security_barrier=true)AS
 SELECT id,NULL::timestamptz AS created_at,jsonb_build_object('id',id,'limit_microusd',limit_microusd,'spent_microusd',spent_microusd,
 'reserved_microusd',reserved_microusd,'available_microusd',limit_microusd-spent_microusd-reserved_microusd,
 'accounting_scope','overlapping_ceiling_not_separate_bill')AS record FROM quant.budget_accounts WHERE id LIKE 'model:%';
CREATE VIEW quant_public.program_catalog WITH(security_barrier=true)AS
 SELECT id,created_at,jsonb_build_object('id',id,'created_at',created_at,'object_hash',object_hash,'availability_basis',document->>'availability_basis',
 'instrument_count',CASE WHEN jsonb_typeof(document->'instruments')='array'THEN jsonb_array_length(document->'instruments')ELSE 0 END,
 'qualified',false,'live_eligible',false)AS record FROM quant.catalog_snapshots;
CREATE VIEW quant_public.program_gates WITH(security_barrier=true)AS
 SELECT p.id,p.created_at,jsonb_build_object('id',p.id,'created_at',p.created_at,'phase',p.phase,'scope',p.scope,
 'reviews',(SELECT count(*)FROM quant.gate_reviews r WHERE r.proposal_id=p.id),
 'approved_software_reviews',(SELECT count(*)FROM quant.gate_reviews r WHERE r.proposal_id=p.id AND r.outcome='approved'AND p.scope='software'),
 'rejected_reviews',(SELECT count(*)FROM quant.gate_reviews r WHERE r.proposal_id=p.id AND r.outcome='rejected'),
 'inconclusive_reviews',(SELECT count(*)FROM quant.gate_reviews r WHERE r.proposal_id=p.id AND r.outcome='inconclusive'),
 'scientific_qualification',false,'live_capital_authorization',false)AS record FROM quant.gate_proposals p;
CREATE VIEW quant_public.program_restrictions WITH(security_barrier=true)AS
 SELECT r.restriction_id AS id,r.created_at,jsonb_build_object('id',r.restriction_id,'created_at',r.created_at,'subject_id',r.subject_id,
 'blocking',r.blocking,'resolved',EXISTS(SELECT 1 FROM quant.restriction_resolutions s WHERE s.restriction_id=r.restriction_id),
 'reason_retained_in_operator_record',true)AS record FROM quant.data_restrictions r;
CREATE VIEW quant_public.program_evidence WITH(security_barrier=true)AS
 SELECT id,created_at,jsonb_build_object('id',id,'created_at',created_at,'kind',kind,'qualified',false,'live_eligible',false)AS record FROM quant.evidence_artifacts;
CREATE VIEW quant_public.program_monitors WITH(security_barrier=true)AS
 SELECT p.id,p.created_at,jsonb_build_object('id',p.id,'created_at',p.created_at,'strategy_id',p.payload->>'strategy_id',
 'frozen_at',p.payload->'frozen_at','planned_looks',CASE WHEN jsonb_typeof(p.payload->'looks')='array'THEN jsonb_array_length(p.payload->'looks')ELSE 0 END,
 'event_count',(SELECT count(*)FROM quant.evidence_monitor_events e WHERE e.plan_id=p.id),
 'recorded_looks',(SELECT count(*)FROM quant.evidence_monitor_events e WHERE e.plan_id=p.id AND e.payload->>'event'='look'),
 'missing_looks',(SELECT count(*)FROM quant.evidence_monitor_events e WHERE e.plan_id=p.id AND e.payload->>'event'='missing'),
 'contamination_recorded',EXISTS(SELECT 1 FROM quant.evidence_monitor_events e WHERE e.plan_id=p.id AND e.payload->>'event'='contamination'),
 'last_control_event',(SELECT e.payload->>'event'FROM quant.evidence_monitor_events e WHERE e.plan_id=p.id AND e.payload->>'event'IN('stop','restart')ORDER BY e.sequence DESC LIMIT 1),
 'qualified',false,'live_eligible',false)AS record FROM quant.evidence_monitor_plans p;
CREATE VIEW quant_public.program_execution WITH(security_barrier=true)AS
 SELECT h.lane_id AS id,h.updated_at AS created_at,jsonb_build_object('id',h.lane_id,'updated_at',h.updated_at,'version',h.version,
 'snapshot_hash',h.snapshot_hash,'environment',h.snapshot#>>'{definition,environment}',
 'activated',h.snapshot->'activated','killed',h.snapshot->'killed','revocation_epoch',h.snapshot->'revocation_epoch',
 'order_count',CASE WHEN jsonb_typeof(h.snapshot->'orders')='object'THEN(SELECT count(*)FROM jsonb_object_keys(h.snapshot->'orders'))ELSE 0 END,
 'incident_count',CASE WHEN jsonb_typeof(h.snapshot->'incidents')='array'THEN jsonb_array_length(h.snapshot->'incidents')ELSE 0 END,
 'capital_authority_details_excluded',true)AS record FROM quant.execution_heads h;
CREATE VIEW quant_public.program_incidents WITH(security_barrier=true)AS
 SELECT h.lane_id||':'||i.ordinality::text AS id,
 CASE WHEN i.incident->>'at'~'^[0-9]{1,12}$'THEN to_timestamp((i.incident->>'at')::double precision)ELSE h.updated_at END AS created_at,
 jsonb_build_object('id',h.lane_id||':'||i.ordinality::text,'lane_id',h.lane_id,'sequence',i.ordinality,
 'at',i.incident->'at','revocation_epoch',i.incident->'epoch','reason_retained_in_operator_record',true)AS record
 FROM quant.execution_heads h CROSS JOIN LATERAL jsonb_array_elements(CASE WHEN jsonb_typeof(h.snapshot->'incidents')='array'THEN h.snapshot->'incidents'ELSE'[]'::jsonb END)WITH ORDINALITY AS i(incident,ordinality);
REVOKE ALL ON quant_public.program_campaigns,quant_public.program_schedules,quant_public.program_model_calls,quant_public.program_model_budgets,
 quant_public.program_catalog,quant_public.program_gates,quant_public.program_restrictions,quant_public.program_evidence,
 quant_public.program_monitors,quant_public.program_execution,quant_public.program_incidents FROM PUBLIC;
