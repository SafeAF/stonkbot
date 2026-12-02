-- Research declarations are not permission to disclose data to a model. Only
-- a separately authenticated operator can approve exact immutable source bytes.
CREATE TABLE quant.ai_source_approvals(
 id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),
 source_id text NOT NULL REFERENCES quant.sources(id),
 source_record jsonb NOT NULL CHECK(pg_column_size(source_record)<=2097152),
 source_record_digest text NOT NULL CHECK(source_record_digest~'^[0-9a-f]{64}$'),
 evidence_hash text NOT NULL CHECK(evidence_hash~'^[0-9a-f]{64}$'),
 approved_at bigint NOT NULL CHECK(approved_at>=0),
 expires_at bigint NOT NULL CHECK(expires_at>approved_at AND expires_at-approved_at<=2678400),
 review_reference text NOT NULL CHECK(length(btrim(review_reference))BETWEEN 1 AND 2048),
 actor name NOT NULL DEFAULT session_user,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX ai_source_approval_lookup ON quant.ai_source_approvals(source_id,expires_at);
CREATE TABLE quant.ai_source_revocations(
 id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),
 approval_id text NOT NULL UNIQUE REFERENCES quant.ai_source_approvals(id),
 evidence_hash text NOT NULL CHECK(evidence_hash~'^[0-9a-f]{64}$'),
 reason text NOT NULL CHECK(length(btrim(reason))BETWEEN 1 AND 2048),
 actor name NOT NULL DEFAULT session_user,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE FUNCTION quant.immutable_ai_source_authority()RETURNS trigger LANGUAGE plpgsql SET search_path=pg_catalog AS $$BEGIN RAISE EXCEPTION 'AI source authority is append-only';END$$;
CREATE TRIGGER immutable_ai_source_approvals BEFORE UPDATE OR DELETE ON quant.ai_source_approvals FOR EACH ROW EXECUTE FUNCTION quant.immutable_ai_source_authority();
CREATE TRIGGER immutable_ai_source_revocations BEFORE UPDATE OR DELETE ON quant.ai_source_revocations FOR EACH ROW EXECUTE FUNCTION quant.immutable_ai_source_authority();
CREATE FUNCTION quant.require_ai_source_operator()RETURNS void LANGUAGE plpgsql SET search_path=pg_catalog AS $$BEGIN
 IF session_user<>'kerrco_validation_operator'AND NOT(session_user='kerrco_admin'AND current_database()='kerrco_quant_test')THEN RAISE EXCEPTION 'actual independent AI source operator required' USING ERRCODE='42501';END IF;
END$$;
CREATE FUNCTION quant.ai_source_for_review(p_source text)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE result jsonb;BEGIN
 PERFORM quant.require_ai_source_operator();
 SELECT record INTO result FROM quant.sources WHERE id=p_source;
 IF NOT FOUND THEN RAISE EXCEPTION 'exact source absent';END IF;
 RETURN result;
END$$;
CREATE FUNCTION quant.approve_ai_source(p_id text,p_source text,p_record jsonb,p_record_digest text,p_evidence text,p_approved bigint,p_expires bigint,p_review text)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE old quant.ai_source_approvals%ROWTYPE;clock bigint;license_end numeric;BEGIN
 PERFORM quant.require_ai_source_operator();
 PERFORM pg_advisory_xact_lock(71715561298373);
 SELECT *INTO old FROM quant.ai_source_approvals WHERE id=p_id;
 IF FOUND THEN
  IF ROW(old.source_id,old.source_record,old.source_record_digest,old.evidence_hash,old.approved_at,old.expires_at,old.review_reference)IS DISTINCT FROM ROW(p_source,p_record,p_record_digest,p_evidence,p_approved,p_expires,p_review)THEN RAISE EXCEPTION 'immutable AI source approval identity conflict';END IF;
  IF EXISTS(SELECT 1 FROM quant.ai_source_revocations WHERE approval_id=p_id)THEN RAISE EXCEPTION 'revoked approval cannot be renewed or restored';END IF;
  RETURN jsonb_build_object('approval_id',p_id,'source_id',p_source,'expires_at',old.expires_at,'newly_approved',false);
 END IF;
 clock:=floor(extract(epoch FROM clock_timestamp()))::bigint;
 IF p_id IS NULL OR p_id!~'^[0-9a-f]{64}$'OR p_record_digest IS NULL OR p_record_digest!~'^[0-9a-f]{64}$'OR p_evidence IS NULL OR p_evidence!~'^[0-9a-f]{64}$'
  OR p_approved IS NULL OR p_expires IS NULL OR p_approved<clock-60 OR p_approved>clock+5 OR p_expires<=clock OR p_expires<=p_approved OR p_expires-p_approved>2678400
  OR p_review IS NULL OR length(btrim(p_review))NOT BETWEEN 1 AND 2048
  OR p_record->>'schema'IS DISTINCT FROM'research-source/1'
  OR p_record#>'{license,ai_use_permitted}'IS DISTINCT FROM'true'::jsonb
  OR p_record#>'{license,storage_permitted}'IS DISTINCT FROM'true'::jsonb
  OR p_record#>'{license,research_permitted}'IS DISTINCT FROM'true'::jsonb
  OR NOT EXISTS(SELECT 1 FROM quant.sources WHERE id=p_source AND record=p_record)THEN RAISE EXCEPTION 'invalid, expired, non-AI or mismatched exact source approval';END IF;
 IF p_record#>>'{license,expires_at}'IS NOT NULL THEN
  IF jsonb_typeof(p_record#>'{license,expires_at}')<>'number'OR p_record#>>'{license,expires_at}'!~'^[0-9]{1,19}$'THEN RAISE EXCEPTION 'invalid source license expiry';END IF;
  license_end:=(p_record#>>'{license,expires_at}')::numeric;
  IF p_expires>license_end THEN RAISE EXCEPTION 'approval cannot outlive source license';END IF;
 END IF;
 INSERT INTO quant.ai_source_approvals(id,source_id,source_record,source_record_digest,evidence_hash,approved_at,expires_at,review_reference)VALUES(p_id,p_source,p_record,p_record_digest,p_evidence,p_approved,p_expires,p_review);
 RETURN jsonb_build_object('approval_id',p_id,'source_id',p_source,'expires_at',p_expires,'newly_approved',true);
END$$;
CREATE FUNCTION quant.revoke_ai_source(p_id text,p_approval text,p_evidence text,p_reason text)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE old quant.ai_source_revocations%ROWTYPE;BEGIN
 PERFORM quant.require_ai_source_operator();
 PERFORM pg_advisory_xact_lock(71715561298373);
 IF p_id IS NULL OR p_id!~'^[0-9a-f]{64}$'OR p_evidence IS NULL OR p_evidence!~'^[0-9a-f]{64}$'OR p_reason IS NULL OR length(btrim(p_reason))NOT BETWEEN 1 AND 2048 THEN RAISE EXCEPTION 'invalid AI source revocation';END IF;
 SELECT *INTO old FROM quant.ai_source_revocations WHERE approval_id=p_approval;
 IF FOUND THEN
  IF ROW(old.id,old.evidence_hash,old.reason)IS DISTINCT FROM ROW(p_id,p_evidence,p_reason)THEN RAISE EXCEPTION 'AI source revocation is irreversible';END IF;
  RETURN jsonb_build_object('revocation_id',old.id,'approval_id',p_approval,'newly_revoked',false);
 END IF;
 INSERT INTO quant.ai_source_revocations(id,approval_id,evidence_hash,reason)VALUES(p_id,p_approval,p_evidence,p_reason);
 RETURN jsonb_build_object('revocation_id',p_id,'approval_id',p_approval,'newly_revoked',true);
END$$;
CREATE OR REPLACE VIEW quant_public.ai_sources WITH(security_barrier=true)AS
 SELECT s.id,s.record,s.created_at FROM quant.sources s WHERE
 s.record#>'{license,ai_use_permitted}'='true'::jsonb AND s.record#>'{license,storage_permitted}'='true'::jsonb AND s.record#>'{license,research_permitted}'='true'::jsonb
 AND CASE WHEN s.record#>>'{license,expires_at}'IS NULL THEN true
 WHEN jsonb_typeof(s.record#>'{license,expires_at}')='number'AND s.record#>>'{license,expires_at}'~'^[0-9]{1,19}$'
 THEN(s.record#>>'{license,expires_at}')::numeric>extract(epoch FROM clock_timestamp())ELSE false END
 AND EXISTS(SELECT 1 FROM quant.ai_source_approvals a WHERE a.source_id=s.id AND a.source_record=s.record
  AND a.approved_at<=extract(epoch FROM clock_timestamp())AND a.expires_at>extract(epoch FROM clock_timestamp())
  AND NOT EXISTS(SELECT 1 FROM quant.ai_source_revocations r WHERE r.approval_id=a.id));
-- A one-shot model admission must have permission for its entire bounded HTTP
-- timeout. The caller holds advisory lock 73 through outcome persistence;
-- revocation commits cannot cross an already admitted disclosure boundary.
CREATE FUNCTION quant.model_source(p_source text,p_until bigint)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE result jsonb;clock bigint;BEGIN
 IF session_user<>'kerrco_model'AND NOT(session_user='kerrco_admin'AND current_database()='kerrco_quant_test')THEN RAISE EXCEPTION 'actual model process required' USING ERRCODE='42501';END IF;
 clock:=floor(extract(epoch FROM clock_timestamp()))::bigint;
 IF p_until IS NULL OR p_until<clock OR p_until-clock>120 THEN RAISE EXCEPTION 'bounded model source permission horizon required';END IF;
 SELECT s.record INTO result FROM quant_public.ai_sources s WHERE s.id=p_source
  AND CASE WHEN s.record#>>'{license,expires_at}'IS NULL THEN true ELSE(s.record#>>'{license,expires_at}')::numeric>=p_until END
  AND EXISTS(SELECT 1 FROM quant.ai_source_approvals a WHERE a.source_id=s.id AND a.source_record=s.record AND a.approved_at<=clock AND a.expires_at>=p_until AND NOT EXISTS(SELECT 1 FROM quant.ai_source_revocations r WHERE r.approval_id=a.id));
 IF NOT FOUND THEN RAISE EXCEPTION 'operator-approved source absent, revoked, or expires within call bound';END IF;
 RETURN result;
END$$;
REVOKE ALL ON quant.ai_source_approvals,quant.ai_source_revocations FROM PUBLIC;
REVOKE ALL ON FUNCTION quant.immutable_ai_source_authority(),quant.require_ai_source_operator(),quant.ai_source_for_review(text),quant.approve_ai_source(text,text,jsonb,text,text,bigint,bigint,text),quant.revoke_ai_source(text,text,text,text),quant.model_source(text,bigint)FROM PUBLIC;
