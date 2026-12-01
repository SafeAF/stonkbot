-- Later independent lineage review must not silently preserve an obsolete
-- qualification. Original reports remain immutable; current review is separate.
CREATE TABLE quant_validation_private.lineage_review_holds(request_id text PRIMARY KEY REFERENCES quant_validation_private.reservations(request_id),detected_by_family text NOT NULL REFERENCES quant_validation_private.families(id),actor name NOT NULL DEFAULT session_user,reason text NOT NULL DEFAULT 'multiple consumed disclosures in declared information-family lineage',created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TRIGGER immutable_lineage_review_hold BEFORE UPDATE OR DELETE ON quant_validation_private.lineage_review_holds FOR EACH ROW EXECUTE FUNCTION quant_validation_private.immutable();
CREATE FUNCTION quant_validation_private.refresh_lineage_holds(p_family text)RETURNS void LANGUAGE plpgsql SET search_path=pg_catalog AS $$DECLARE linked text[];BEGIN
 SELECT array_agg(x)INTO linked FROM quant_validation_private.family_closure(p_family)x;
 IF (SELECT count(*)FROM quant_validation_private.reservations WHERE family_id=ANY(linked))>1 THEN
  INSERT INTO quant_validation_private.lineage_review_holds(request_id,detected_by_family)SELECT request_id,p_family FROM quant_validation_private.reservations WHERE family_id=ANY(linked)ON CONFLICT DO NOTHING;
 END IF;
END$$;
CREATE FUNCTION quant_validation_private.current_review(p_request text,p_historical jsonb)RETURNS jsonb LANGUAGE plpgsql STABLE SET search_path=pg_catalog AS $$DECLARE held boolean;BEGIN
 SELECT EXISTS(SELECT 1 FROM quant_validation_private.lineage_review_holds WHERE request_id=p_request)INTO held;
 RETURN jsonb_build_object('review_required',held,'effective_qualified_for_bounded_research_claim',NOT held AND COALESCE((p_historical->>'qualified_for_bounded_research_claim')::boolean,false),'effective_outcome',CASE WHEN held THEN 'REVIEW_REQUIRED'ELSE COALESCE(p_historical->>'outcome','AWAITING_REPORT')END,'reason',CASE WHEN held THEN 'declared information-family lineage contains multiple consumed disclosures; independent review required'ELSE 'no lineage review hold'END);
END$$;
CREATE FUNCTION quant_validation_private.reviewed_report(p_request text,p_historical jsonb)RETURNS jsonb LANGUAGE sql STABLE SET search_path=pg_catalog AS $$SELECT CASE WHEN p_historical IS NULL THEN NULL ELSE jsonb_build_object('historical_report',p_historical,'current_review',quant_validation_private.current_review(p_request,p_historical))END$$;

-- Move the reviewed original operations into the inaccessible private schema.
-- Their authenticated-session guards continue to run inside the new wrappers.
ALTER FUNCTION quant_validation.register_family(text,jsonb)SET SCHEMA quant_validation_private;
ALTER FUNCTION quant_validation_private.register_family(text,jsonb)RENAME TO register_family_core_before_review;
ALTER FUNCTION quant_validation.reserve(text,integer)SET SCHEMA quant_validation_private;
ALTER FUNCTION quant_validation_private.reserve(text,integer)RENAME TO reserve_core_before_review;
ALTER FUNCTION quant_validation.finish_reserved(text,bigint,jsonb)SET SCHEMA quant_validation_private;
ALTER FUNCTION quant_validation_private.finish_reserved(text,bigint,jsonb)RENAME TO finish_core_before_review;
ALTER FUNCTION quant_validation.status(text)SET SCHEMA quant_validation_private;
ALTER FUNCTION quant_validation_private.status(text)RENAME TO status_core_before_review;

CREATE FUNCTION quant_validation.register_family(p_id text,p_definition jsonb)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validation_operator');
 PERFORM pg_advisory_xact_lock(71715561298331);
 PERFORM quant_validation_private.register_family_core_before_review(p_id,p_definition);
 PERFORM quant_validation_private.refresh_lineage_holds(p_id);
END$$;
CREATE FUNCTION quant_validation.reserve(p_id text,p_seconds integer)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE answer jsonb;BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validator');
 answer=quant_validation_private.reserve_core_before_review(p_id,p_seconds);
 IF answer->>'state'='completed'THEN answer=jsonb_set(answer,'{report}',quant_validation_private.reviewed_report(p_id,answer->'report'));END IF;
 RETURN answer;
END$$;
CREATE FUNCTION quant_validation.finish_reserved(p_id text,p_fence bigint,p_report jsonb)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE original jsonb;BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validator');
 -- Serialize acceptance against newly disclosed family relationships. An exact
 -- old completed report may be retrieved, always carrying the current hold.
 PERFORM pg_advisory_xact_lock(71715561298331);
 IF p_report->>'outcome'='QUALIFIED_FOR_BOUNDED_RESEARCH_CLAIM'AND EXISTS(SELECT 1 FROM quant_validation_private.lineage_review_holds WHERE request_id=p_id)AND NOT EXISTS(SELECT 1 FROM quant_validation_private.reservations WHERE request_id=p_id AND state='completed'AND report=p_report)THEN RAISE EXCEPTION 'current information-family review hold denies new qualification';END IF;
 IF p_report->>'outcome'='QUALIFIED_FOR_BOUNDED_RESEARCH_CLAIM'AND NOT EXISTS(SELECT 1 FROM quant_validation_private.requests r JOIN quant_validation_private.policies p ON p.id=r.policy_id JOIN quant_validation_private.calibrations c ON c.payload->>'policy_id'=r.policy_id AND c.payload->>'runner_id'=r.bundle->>'runner_id'AND c.payload->>'complete_program_identity'=r.bundle->>'complete_program_identity'AND c.payload->>'evidence_manifest_id'=p.payload->>'calibration_evidence_id'WHERE r.id=p_id AND r.bundle->>'complete_program_identity'~'^[0-9a-f]{64}$')AND NOT EXISTS(SELECT 1 FROM quant_validation_private.reservations WHERE request_id=p_id AND state='completed'AND report=p_report)THEN RAISE EXCEPTION 'matching frozen complete-program calibration required';END IF;
 original=quant_validation_private.finish_core_before_review(p_id,p_fence,p_report);
 RETURN quant_validation_private.reviewed_report(p_id,original);
END$$;
CREATE OR REPLACE FUNCTION quant_validation.read_reserved(p_id text,p_fence bigint)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE answer jsonb;BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validator');
 UPDATE quant_validation_private.reservations SET state='reading',read_at=clock_timestamp() WHERE request_id=p_id AND owner=session_user AND fence=p_fence AND state='reserved'AND lease_until>clock_timestamp()AND NOT EXISTS(SELECT 1 FROM quant_validation_private.cancellations WHERE request_id=p_id);
 IF NOT FOUND THEN RAISE EXCEPTION 'spent, cancelled, or stale disclosure fence';END IF;
 SELECT jsonb_build_object('request',r.bundle,'policy',p.payload,'private_payload',d.payload,'calibration',(SELECT c.payload FROM quant_validation_private.calibrations c WHERE c.payload->>'policy_id'=r.policy_id AND c.payload->>'runner_id'=r.bundle->>'runner_id'AND c.payload->>'evidence_manifest_id'=p.payload->>'calibration_evidence_id'AND c.payload->>'complete_program_identity'=r.bundle->>'complete_program_identity' ORDER BY c.id LIMIT 1))INTO answer FROM quant_validation_private.requests r JOIN quant_validation_private.policies p ON p.id=r.policy_id JOIN quant_validation_private.partitions d ON d.id=r.partition_id WHERE r.id=p_id;
 INSERT INTO quant_validation_private.audit(action,request_id)VALUES('private_input_released_once',p_id);
 RETURN answer;
END$$;
CREATE FUNCTION quant_validation.preflight_runner(p_id text,p_runner text)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validator');
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.requests WHERE id=p_id AND bundle->>'runner_id'=p_runner)THEN RAISE EXCEPTION 'frozen runner differs from installed binary; no disclosure reserved';END IF;
END$$;
CREATE FUNCTION quant_validation.status(p_id text)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE answer jsonb;original jsonb;BEGIN
 answer=quant_validation_private.status_core_before_review(p_id);
 IF answer IS NULL THEN RETURN NULL;END IF;
 original=answer->'report';
 IF original='null'::jsonb THEN original=NULL;END IF;
 answer=jsonb_set(answer,'{report}',COALESCE(quant_validation_private.reviewed_report(p_id,original),'null'::jsonb));
 RETURN answer||jsonb_build_object('current_review',quant_validation_private.current_review(p_id,original));
END$$;

REVOKE ALL ON quant_validation_private.lineage_review_holds FROM PUBLIC;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA quant_validation_private FROM PUBLIC;
REVOKE ALL ON FUNCTION quant_validation.register_family(text,jsonb),quant_validation.reserve(text,integer),quant_validation.finish_reserved(text,bigint,jsonb),quant_validation.status(text),quant_validation.preflight_runner(text,text)FROM PUBLIC;
DO $$DECLARE actor text;BEGIN FOREACH actor IN ARRAY ARRAY['kerrco_research','kerrco_web','kerrco_validator','kerrco_validation_operator','kerrco_ingest']LOOP IF EXISTS(SELECT 1 FROM pg_roles WHERE rolname=actor)THEN EXECUTE format('REVOKE ALL ON ALL FUNCTIONS IN SCHEMA quant_validation_private FROM %I',actor);END IF;END LOOP;END$$;
-- Runtime API grants are explicitly reprovisioned by ROLE_GRANTS_SQL after all
-- migrations, including for the recreated wrappers. Private helpers stay denied.
DO $$DECLARE family text;BEGIN PERFORM pg_advisory_xact_lock(71715561298331);FOR family IN SELECT DISTINCT family_id FROM quant_validation_private.reservations LOOP PERFORM quant_validation_private.refresh_lineage_holds(family);END LOOP;END$$;
