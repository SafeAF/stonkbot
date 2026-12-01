-- Captured provider records are not evidence of complete effective-date action
-- coverage. This immutable review records which claim the actual operator made.
CREATE TABLE quant.action_evidence (
  id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),
  dataset_id text NOT NULL REFERENCES quant.datasets(id),
  acquisition_id text NOT NULL REFERENCES quant.acquisitions(id),
  proposal_id text NOT NULL CHECK(proposal_id ~ '^[0-9a-f]{64}$'),
  coverage_basis text NOT NULL CHECK(coverage_basis IN ('captured_provider_records_only','operator_attested_complete')),
  payload jsonb NOT NULL CHECK(pg_column_size(payload)<=16777216),
  reviewed_by name NOT NULL,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_action_evidence BEFORE UPDATE OR DELETE ON quant.action_evidence
  FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
REVOKE ALL ON quant.action_evidence FROM PUBLIC;

CREATE FUNCTION quant.review_action_evidence(p_id text,p_dataset text,p_payload jsonb)
RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE
  a quant.acquisitions%ROWTYPE;
  old quant.action_evidence%ROWTYPE;
  pages jsonb;
  basis text;
  complete_claim boolean;
  inserted integer;
BEGIN
  IF session_user<>'kerrco_validation_operator' THEN
    RAISE EXCEPTION 'action evidence review requires the actual validation operator login';
  END IF;
  IF p_id IS NULL OR p_dataset IS NULL OR p_payload IS NULL
    OR p_id !~ '^[0-9a-f]{64}$' OR p_dataset !~ '^[0-9a-f]{64}$'
    OR p_payload->>'schema' IS DISTINCT FROM 'reviewed-action-evidence/1'
    OR p_payload->'proposal'->>'schema' IS DISTINCT FROM 'action-evidence-proposal/1'
    OR p_payload->'attestation'->>'schema' IS DISTINCT FROM 'action-coverage-attestation/1'
    OR p_payload->'proposal'->>'dataset_id' IS DISTINCT FROM p_dataset
    OR p_payload->'stream'->>'dataset_id' IS DISTINCT FROM p_dataset
    OR p_payload->>'qualified' IS DISTINCT FROM 'false'
    OR p_payload->>'live_eligible' IS DISTINCT FROM 'false'
    OR p_payload->'proposal'->'blockers' IS DISTINCT FROM '[]'::jsonb
    OR p_payload->'attestation'->>'captured_records_reviewed' IS DISTINCT FROM 'true'
    OR p_payload->'attestation'->>'corrected_history_acknowledged' IS DISTINCT FROM 'true'
    OR pg_column_size(p_payload)>16777216 THEN
    RAISE EXCEPTION 'invalid action review payload';
  END IF;
  basis:=p_payload->'attestation'->>'coverage_basis';
  IF basis IS NULL OR basis NOT IN ('captured_provider_records_only','operator_attested_complete')
    OR p_payload->'stream'->'review'->>'coverage_basis' IS DISTINCT FROM basis THEN
    RAISE EXCEPTION 'invalid action coverage claim';
  END IF;
  complete_claim:=basis='operator_attested_complete';
  IF NOT complete_claim AND
    (p_payload->'attestation'->>'knowledge_limitations_accepted' IS DISTINCT FROM 'true'
      OR p_payload->'stream'->'review'->>'knowledge_limitations_accepted' IS DISTINCT FROM 'true') THEN
    RAISE EXCEPTION 'captured-only review must accept explicit knowledge limitations';
  END IF;
  IF p_payload->'attestation'->>'effective_interval_complete_attested' IS DISTINCT FROM complete_claim::text
    OR p_payload->'attestation'->>'unsupported_actions_absent_attested' IS DISTINCT FROM complete_claim::text
    OR p_payload->'stream'->'review'->>'supported_action_coverage_attested' IS DISTINCT FROM complete_claim::text
    OR p_payload->'stream'->'review'->>'unsupported_actions_absent_attested' IS DISTINCT FROM complete_claim::text THEN
    RAISE EXCEPTION 'action coverage basis contradicts completeness flags';
  END IF;
  SELECT * INTO a FROM quant.acquisitions WHERE id=p_payload->'proposal'->>'acquisition_id';
  IF NOT FOUND OR a.state<>'completed'
    OR a.output_hash IS DISTINCT FROM p_payload->'proposal'->>'acquisition_output_hash'
    OR a.request->>'provider'<>'alpaca' THEN
    RAISE EXCEPTION 'action review is not bound to a completed Alpaca acquisition';
  END IF;
  SELECT jsonb_agg(jsonb_build_object('request_ordinal',request_ordinal,'raw_hash',raw_hash,'received_at',received_at)
    ORDER BY request_ordinal) INTO pages FROM quant.acquisition_pages
    WHERE acquisition_id=a.id AND accepted AND cursor_in->>'phase'='actions';
  IF pages IS NULL OR pages IS DISTINCT FROM p_payload->'proposal'->'action_pages' THEN
    RAISE EXCEPTION 'action review raw pages differ from immutable acquisition receipts';
  END IF;
  SELECT * INTO old FROM quant.action_evidence WHERE id=p_id;
  IF FOUND THEN
    IF old.dataset_id<>p_dataset OR old.payload<>p_payload THEN
      RAISE EXCEPTION 'action evidence identity conflict';
    END IF;
    RETURN;
  END IF;
  INSERT INTO quant.action_evidence(id,dataset_id,acquisition_id,proposal_id,coverage_basis,payload,reviewed_by)
    VALUES(p_id,p_dataset,a.id,p_payload->'attestation'->>'proposal_id',basis,p_payload,session_user)
    ON CONFLICT(id) DO NOTHING;
  GET DIAGNOSTICS inserted=ROW_COUNT;
  IF inserted=0 THEN
    SELECT * INTO old FROM quant.action_evidence WHERE id=p_id;
    IF old.dataset_id<>p_dataset OR old.payload<>p_payload THEN
      RAISE EXCEPTION 'action evidence identity conflict';
    END IF;
    RETURN;
  END IF;
  INSERT INTO quant.audit(action,entity_id,detail) VALUES('action_evidence_reviewed',p_id,
    jsonb_build_object('dataset_id',p_dataset,'acquisition_id',a.id,'coverage_basis',basis,
      'reviewed_by',session_user,'qualified',false,'live_eligible',false));
END
$$;
REVOKE ALL ON FUNCTION quant.review_action_evidence(text,text,jsonb) FROM PUBLIC;
