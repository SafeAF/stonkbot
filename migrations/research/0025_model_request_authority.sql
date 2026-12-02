-- A research-authored question/model identifier can itself contain protected
-- data. Source approval alone is insufficient: approve the complete exact
-- request and currently loaded trusted runner before any optional disclosure.
CREATE TABLE quant.model_request_approvals(
 id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),
 request_digest text NOT NULL CHECK(request_digest~'^[0-9a-f]{64}$'),
 definition jsonb NOT NULL CHECK(pg_column_size(definition)<=131072),
 runner_digest text NOT NULL CHECK(runner_digest~'^[0-9a-f]{64}$'),
 evidence_hash text NOT NULL CHECK(evidence_hash~'^[0-9a-f]{64}$'),
 approved_at bigint NOT NULL CHECK(approved_at>=0),
 expires_at bigint NOT NULL CHECK(expires_at>approved_at AND expires_at-approved_at<=2678400),
 review_reference text NOT NULL CHECK(length(btrim(review_reference))BETWEEN 1 AND 2048),
 actor name NOT NULL DEFAULT session_user,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE INDEX model_request_approval_lookup ON quant.model_request_approvals(request_digest,runner_digest,expires_at);
CREATE TABLE quant.model_request_revocations(
 id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),
 approval_id text NOT NULL UNIQUE REFERENCES quant.model_request_approvals(id),
 evidence_hash text NOT NULL CHECK(evidence_hash~'^[0-9a-f]{64}$'),
 reason text NOT NULL CHECK(length(btrim(reason))BETWEEN 1 AND 2048),
 actor name NOT NULL DEFAULT session_user,
 created_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TRIGGER immutable_model_request_approvals BEFORE UPDATE OR DELETE ON quant.model_request_approvals FOR EACH ROW EXECUTE FUNCTION quant.immutable_ai_source_authority();
CREATE TRIGGER immutable_model_request_revocations BEFORE UPDATE OR DELETE ON quant.model_request_revocations FOR EACH ROW EXECUTE FUNCTION quant.immutable_ai_source_authority();
CREATE FUNCTION quant.approve_model_request(p_id text,p_digest text,p_definition jsonb,p_runner text,p_evidence text,p_approved bigint,p_expires bigint,p_review text)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE old quant.model_request_approvals%ROWTYPE;clock bigint;BEGIN
 PERFORM quant.require_ai_source_operator();
 PERFORM pg_advisory_xact_lock(71715561298373);
 SELECT *INTO old FROM quant.model_request_approvals WHERE id=p_id;
 IF FOUND THEN
  IF ROW(old.request_digest,old.definition,old.runner_digest,old.evidence_hash,old.approved_at,old.expires_at,old.review_reference)IS DISTINCT FROM ROW(p_digest,p_definition,p_runner,p_evidence,p_approved,p_expires,p_review)THEN RAISE EXCEPTION 'immutable model request approval conflict';END IF;
  IF EXISTS(SELECT 1 FROM quant.model_request_revocations WHERE approval_id=p_id)THEN RAISE EXCEPTION 'revoked model request approval cannot be restored';END IF;
  RETURN jsonb_build_object('approval_id',p_id,'request_digest',p_digest,'runner_digest',p_runner,'expires_at',old.expires_at,'newly_approved',false);
 END IF;
 clock:=floor(extract(epoch FROM clock_timestamp()))::bigint;
 IF p_id IS NULL OR p_id!~'^[0-9a-f]{64}$'OR p_digest IS NULL OR p_digest!~'^[0-9a-f]{64}$'OR p_runner IS NULL OR p_runner!~'^[0-9a-f]{64}$'OR p_evidence IS NULL OR p_evidence!~'^[0-9a-f]{64}$'
  OR p_approved IS NULL OR p_expires IS NULL OR p_approved<clock-60 OR p_approved>clock+5 OR p_expires<=clock OR p_expires<=p_approved OR p_expires-p_approved>2678400
  OR p_review IS NULL OR length(btrim(p_review))NOT BETWEEN 1 AND 2048
  OR p_definition->>'schema'IS DISTINCT FROM'research-model-request/1'
  OR p_definition#>>'{price,valid_until}'IS NULL OR jsonb_typeof(p_definition#>'{price,valid_until}')<>'number'
  OR p_definition#>>'{price,valid_until}'!~'^[0-9]{1,19}$'THEN RAISE EXCEPTION 'invalid exact model request approval';END IF;
 IF p_expires>(p_definition#>>'{price,valid_until}')::numeric THEN RAISE EXCEPTION 'model request approval cannot outlive its frozen price schedule';END IF;
 INSERT INTO quant.model_request_approvals(id,request_digest,definition,runner_digest,evidence_hash,approved_at,expires_at,review_reference)VALUES(p_id,p_digest,p_definition,p_runner,p_evidence,p_approved,p_expires,p_review);
 RETURN jsonb_build_object('approval_id',p_id,'request_digest',p_digest,'runner_digest',p_runner,'expires_at',p_expires,'newly_approved',true);
END$$;
CREATE FUNCTION quant.revoke_model_request(p_id text,p_approval text,p_evidence text,p_reason text)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE old quant.model_request_revocations%ROWTYPE;BEGIN
 PERFORM quant.require_ai_source_operator();
 PERFORM pg_advisory_xact_lock(71715561298373);
 IF p_id IS NULL OR p_id!~'^[0-9a-f]{64}$'OR p_evidence IS NULL OR p_evidence!~'^[0-9a-f]{64}$'OR p_reason IS NULL OR length(btrim(p_reason))NOT BETWEEN 1 AND 2048 THEN RAISE EXCEPTION 'invalid model request revocation';END IF;
 SELECT *INTO old FROM quant.model_request_revocations WHERE approval_id=p_approval;
 IF FOUND THEN
  IF ROW(old.id,old.evidence_hash,old.reason)IS DISTINCT FROM ROW(p_id,p_evidence,p_reason)THEN RAISE EXCEPTION 'model request revocation is irreversible';END IF;
  RETURN jsonb_build_object('revocation_id',old.id,'approval_id',p_approval,'newly_revoked',false);
 END IF;
 INSERT INTO quant.model_request_revocations(id,approval_id,evidence_hash,reason)VALUES(p_id,p_approval,p_evidence,p_reason);
 RETURN jsonb_build_object('revocation_id',p_id,'approval_id',p_approval,'newly_revoked',true);
END$$;
CREATE FUNCTION quant.approved_model_request(p_digest text,p_definition jsonb,p_runner text,p_until bigint)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE result jsonb;clock bigint;BEGIN
 IF session_user<>'kerrco_model'AND NOT(session_user='kerrco_admin'AND current_database()='kerrco_quant_test')THEN RAISE EXCEPTION 'actual model process required' USING ERRCODE='42501';END IF;
 clock:=floor(extract(epoch FROM clock_timestamp()))::bigint;
 IF p_until IS NULL OR p_until<clock OR p_until-clock>121 THEN RAISE EXCEPTION 'bounded model request horizon required';END IF;
 SELECT jsonb_build_object('approval_id',a.id,'expires_at',a.expires_at)INTO result FROM quant.model_request_approvals a
  WHERE a.request_digest=p_digest AND a.definition=p_definition AND a.runner_digest=p_runner AND a.approved_at<=clock AND a.expires_at>=p_until
  AND NOT EXISTS(SELECT 1 FROM quant.model_request_revocations r WHERE r.approval_id=a.id)ORDER BY a.id LIMIT 1;
 IF NOT FOUND THEN RAISE EXCEPTION 'exact operator-approved model request/runner absent, revoked or expires within call bound';END IF;
 RETURN result;
END$$;
-- Add ceil-UTC fractional-second allowance to the originally applied horizon;
-- the application still encloses all final queries+send in one <=120s deadline.
CREATE OR REPLACE FUNCTION quant.model_source(p_source text,p_until bigint)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE result jsonb;clock bigint;BEGIN
 IF session_user<>'kerrco_model'AND NOT(session_user='kerrco_admin'AND current_database()='kerrco_quant_test')THEN RAISE EXCEPTION 'actual model process required' USING ERRCODE='42501';END IF;
 clock:=floor(extract(epoch FROM clock_timestamp()))::bigint;
 IF p_until IS NULL OR p_until<clock OR p_until-clock>121 THEN RAISE EXCEPTION 'bounded model source permission horizon required';END IF;
 SELECT s.record INTO result FROM quant_public.ai_sources s WHERE s.id=p_source
  AND CASE WHEN s.record#>>'{license,expires_at}'IS NULL THEN true ELSE(s.record#>>'{license,expires_at}')::numeric>=p_until END
  AND EXISTS(SELECT 1 FROM quant.ai_source_approvals a WHERE a.source_id=s.id AND a.source_record=s.record AND a.approved_at<=clock AND a.expires_at>=p_until AND NOT EXISTS(SELECT 1 FROM quant.ai_source_revocations r WHERE r.approval_id=a.id));
 IF NOT FOUND THEN RAISE EXCEPTION 'operator-approved source absent, revoked, or expires within call bound';END IF;
 RETURN result;
END$$;
REVOKE ALL ON quant.model_request_approvals,quant.model_request_revocations FROM PUBLIC;
REVOKE ALL ON FUNCTION quant.approve_model_request(text,text,jsonb,text,text,bigint,bigint,text),quant.revoke_model_request(text,text,text,text),quant.approved_model_request(text,jsonb,text,bigint)FROM PUBLIC;
