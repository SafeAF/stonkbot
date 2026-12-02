-- Read-only bridge to CURRENT coarse independent confirmation. Never returns
-- sealed data, diagnostics, calibration payloads or a fresh disclosure budget.
CREATE FUNCTION quant_validation.execution_status(p_id text)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$
DECLARE q quant_validation_private.requests%ROWTYPE;r quant_validation_private.reservations%ROWTYPE;p jsonb;review jsonb;cancelled boolean;matched boolean;eligible boolean;state text;calibrations jsonb;
BEGIN
 IF session_user NOT IN('kerrco_broker','kerrco_validation_operator','kerrco_admin')THEN RAISE EXCEPTION 'actual execution or independent operator login required';END IF;
 IF p_id IS NULL OR p_id!~'^[0-9a-f]{64}$'THEN RAISE EXCEPTION 'invalid confirmation identity';END IF;
 SELECT *INTO q FROM quant_validation_private.requests WHERE id=p_id;
 IF NOT FOUND THEN RETURN NULL;END IF;
 SELECT *INTO r FROM quant_validation_private.reservations WHERE request_id=p_id;
 SELECT payload INTO p FROM quant_validation_private.policies WHERE id=q.policy_id;
 SELECT EXISTS(SELECT 1 FROM quant_validation_private.cancellations WHERE request_id=p_id)INTO cancelled;
 review:=quant_validation_private.current_review(p_id,r.coarse_report);
 SELECT COALESCE(jsonb_agg(x.id ORDER BY x.id),'[]'::jsonb)INTO calibrations FROM(SELECT c.id FROM quant_validation_private.calibrations c WHERE c.payload->>'policy_id'=q.policy_id AND c.payload->>'runner_id'=q.bundle->>'runner_id'AND c.payload->>'complete_program_identity'=q.bundle->>'complete_program_identity'AND c.payload->>'evidence_manifest_id'=p->>'calibration_evidence_id'ORDER BY c.id LIMIT 256)x;
 matched:=jsonb_array_length(calibrations)>0;
 state:=CASE WHEN cancelled THEN'cancelled'WHEN r.request_id IS NULL THEN'awaiting_disclosure'WHEN r.state IN('reserved','reading')AND r.lease_until<=clock_timestamp()THEN'spent_expired'ELSE r.state END;
 eligible:=state='completed'AND NOT cancelled AND matched AND q.bundle->>'complete_program_identity'~'^[0-9a-f]{64}$'
  AND COALESCE((review->>'effective_qualified_for_bounded_research_claim')::boolean,false)
  AND COALESCE((r.coarse_report->>'calibration_qualified')::boolean,false)
  AND r.coarse_report->>'outcome'='QUALIFIED_FOR_BOUNDED_RESEARCH_CLAIM';
 RETURN jsonb_build_object('schema','execution-scientific-status/1','request_id',p_id,'state',state,'eligible',COALESCE(eligible,false),
  'policy_id',q.policy_id,'runner_id',q.bundle->>'runner_id','complete_program_identity',q.bundle->>'complete_program_identity',
  'calibration_evidence_id',p->>'calibration_evidence_id','matching_calibration_ids',calibrations,'candidates',q.bundle->'candidates',
  'report',quant_validation_private.reviewed_report(p_id,r.coarse_report),'current_review',review,
  'sealed_payload_excluded',true,'live_authority_granted',false);
END$$;
REVOKE ALL ON FUNCTION quant_validation.execution_status(text)FROM PUBLIC;
-- A new lineage hold is also a stop relevant to a currently dispatched intent.
-- It follows the same serialized point-of-no-return convention as revocation.
CREATE TRIGGER lineage_hold_dispatch_gate BEFORE INSERT ON quant_validation_private.lineage_review_holds FOR EACH ROW EXECUTE FUNCTION quant.execution_dispatch_gate();
