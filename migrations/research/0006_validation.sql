-- Protected confirmation. Only a trusted migrator owns these schemas/functions.
-- The separate protected cluster must authenticate these exact session identities.
CREATE SCHEMA quant_validation_private;
CREATE SCHEMA quant_validation;
REVOKE ALL ON SCHEMA quant_validation_private,quant_validation FROM PUBLIC;
CREATE TABLE quant_validation_private.families(id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),definition jsonb NOT NULL,registered_by name NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant_validation_private.partitions(id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),cohort_id text NOT NULL CHECK(cohort_id~'^[0-9a-f]{64}$'),payload jsonb NOT NULL CHECK(pg_column_size(payload)<=67108864),registered_by name NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant_validation_private.partition_aliases(alias text PRIMARY KEY CHECK(length(alias) BETWEEN 1 AND 256),partition_id text NOT NULL REFERENCES quant_validation_private.partitions(id));
CREATE TABLE quant_validation_private.policies(id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),payload jsonb NOT NULL,author name NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant_validation_private.policy_approvals(policy_id text PRIMARY KEY REFERENCES quant_validation_private.policies(id),reviewer name NOT NULL DEFAULT session_user,review_reference text NOT NULL CHECK(review_reference~'^[0-9a-f]{64}$'),created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant_validation_private.calibrations(id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),payload jsonb NOT NULL,reviewer name NOT NULL DEFAULT session_user,review_reference text NOT NULL CHECK(review_reference~'^[0-9a-f]{64}$'),created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant_validation_private.requests(id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),bundle jsonb NOT NULL,family_id text NOT NULL REFERENCES quant_validation_private.families(id),partition_id text NOT NULL REFERENCES quant_validation_private.partitions(id),policy_id text NOT NULL REFERENCES quant_validation_private.policies(id),author name NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant_validation_private.request_approvals(request_id text PRIMARY KEY REFERENCES quant_validation_private.requests(id),reviewer name NOT NULL DEFAULT session_user,review_reference text NOT NULL CHECK(review_reference~'^[0-9a-f]{64}$'),created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant_validation_private.cancellations(request_id text PRIMARY KEY REFERENCES quant_validation_private.requests(id),actor name NOT NULL DEFAULT session_user,reason text NOT NULL CHECK(length(reason) BETWEEN 1 AND 1024),created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant_validation_private.reservations(request_id text PRIMARY KEY REFERENCES quant_validation_private.requests(id),family_id text NOT NULL UNIQUE REFERENCES quant_validation_private.families(id),cohort_id text NOT NULL UNIQUE CHECK(cohort_id~'^[0-9a-f]{64}$'),owner name NOT NULL DEFAULT session_user,fence bigint NOT NULL DEFAULT 1 CHECK(fence=1),state text NOT NULL CHECK(state IN('reserved','reading','completed','cancelled')),lease_until timestamptz NOT NULL,report jsonb,coarse_report jsonb,reserved_at timestamptz NOT NULL DEFAULT clock_timestamp(),read_at timestamptz,completed_at timestamptz,CHECK((state='completed' AND report IS NOT NULL AND coarse_report IS NOT NULL AND completed_at IS NOT NULL) OR(state<>'completed' AND report IS NULL AND coarse_report IS NULL AND completed_at IS NULL)));
CREATE TABLE quant_validation_private.audit(id bigserial PRIMARY KEY,actor name NOT NULL DEFAULT session_user,action text NOT NULL,request_id text,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE FUNCTION quant_validation_private.immutable()RETURNS trigger LANGUAGE plpgsql AS $$BEGIN RAISE EXCEPTION 'protected immutable record' USING ERRCODE='55000';END$$;
DO $$DECLARE t text;BEGIN FOREACH t IN ARRAY ARRAY['families','partitions','partition_aliases','policies','policy_approvals','calibrations','requests','request_approvals','cancellations','audit']LOOP EXECUTE format('CREATE TRIGGER immutable BEFORE UPDATE OR DELETE ON quant_validation_private.%I FOR EACH ROW EXECUTE FUNCTION quant_validation_private.immutable()',t);END LOOP;END$$;
CREATE FUNCTION quant_validation_private.protect_reservation()RETURNS trigger LANGUAGE plpgsql AS $$BEGIN
 IF TG_OP='DELETE' OR ROW(NEW.request_id,NEW.family_id,NEW.cohort_id,NEW.owner,NEW.fence,NEW.lease_until,NEW.reserved_at) IS DISTINCT FROM ROW(OLD.request_id,OLD.family_id,OLD.cohort_id,OLD.owner,OLD.fence,OLD.lease_until,OLD.reserved_at) OR OLD.state IN('completed','cancelled') OR NOT((OLD.state='reserved'AND NEW.state IN('reading','cancelled'))OR(OLD.state='reading'AND NEW.state IN('completed','cancelled'))) THEN RAISE EXCEPTION 'disclosure cannot reset or renew';END IF;RETURN NEW;END$$;
CREATE TRIGGER nonresettable_reservation BEFORE UPDATE OR DELETE ON quant_validation_private.reservations FOR EACH ROW EXECUTE FUNCTION quant_validation_private.protect_reservation();

CREATE FUNCTION quant_validation_private.require_actor(expected name)RETURNS void LANGUAGE plpgsql AS $$BEGIN IF session_user<>expected THEN RAISE EXCEPTION 'authenticated session identity denied' USING ERRCODE='42501';END IF;END$$;

CREATE FUNCTION quant_validation.propose_policy(p_id text,p_payload jsonb)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_research');
 IF p_payload->>'schema' IS DISTINCT FROM 'finite-family-confirmation/1' OR pg_column_size(p_payload)>131072 THEN RAISE EXCEPTION 'invalid policy envelope';END IF;
 INSERT INTO quant_validation_private.policies(id,payload)VALUES(p_id,p_payload)ON CONFLICT DO NOTHING;
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.policies WHERE id=p_id AND payload=p_payload AND author=session_user)THEN RAISE EXCEPTION 'immutable policy identity conflict';END IF;
END$$;
CREATE FUNCTION quant_validation.register_family(p_id text,p_definition jsonb)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validation_operator');
 IF pg_column_size(p_definition)>131072 THEN RAISE EXCEPTION 'family bound';END IF;
 INSERT INTO quant_validation_private.families(id,definition)VALUES(p_id,p_definition)ON CONFLICT DO NOTHING;
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.families WHERE id=p_id AND definition=p_definition)THEN RAISE EXCEPTION 'immutable family identity conflict';END IF;
END$$;
CREATE FUNCTION quant_validation.register_partition(p_id text,p_cohort text,p_payload jsonb)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validation_operator');
 INSERT INTO quant_validation_private.partitions(id,cohort_id,payload)VALUES(p_id,p_cohort,p_payload)ON CONFLICT DO NOTHING;
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.partitions WHERE id=p_id AND cohort_id=p_cohort AND payload=p_payload)THEN RAISE EXCEPTION 'immutable partition identity conflict';END IF;
END$$;
CREATE FUNCTION quant_validation.register_alias(p_alias text,p_partition text)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validation_operator');
 INSERT INTO quant_validation_private.partition_aliases VALUES(p_alias,p_partition)ON CONFLICT DO NOTHING;
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.partition_aliases WHERE alias=p_alias AND partition_id=p_partition)THEN RAISE EXCEPTION 'partition alias cannot change';END IF;
END$$;
CREATE FUNCTION quant_validation.approve_policy(p_id text,p_review text)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validation_operator');
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.policies WHERE id=p_id AND author<>session_user)THEN RAISE EXCEPTION 'independent policy author required';END IF;
 INSERT INTO quant_validation_private.policy_approvals(policy_id,review_reference)VALUES(p_id,p_review)ON CONFLICT DO NOTHING;
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.policy_approvals WHERE policy_id=p_id AND reviewer=session_user AND review_reference=p_review)THEN RAISE EXCEPTION 'immutable policy review conflict';END IF;
END$$;
CREATE FUNCTION quant_validation.approve_calibration(p_id text,p_payload jsonb,p_review text)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validation_operator');
 IF p_payload->>'schema' IS DISTINCT FROM 'reviewed-calibration/1' OR NOT EXISTS(SELECT 1 FROM quant_validation_private.policy_approvals WHERE policy_id=p_payload->>'policy_id')OR pg_column_size(p_payload)>131072 THEN RAISE EXCEPTION 'reviewed policy/calibration envelope required';END IF;
 INSERT INTO quant_validation_private.calibrations(id,payload,review_reference)VALUES(p_id,p_payload,p_review)ON CONFLICT DO NOTHING;
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.calibrations WHERE id=p_id AND payload=p_payload AND review_reference=p_review AND reviewer=session_user)THEN RAISE EXCEPTION 'immutable calibration review conflict';END IF;
END$$;
CREATE FUNCTION quant_validation.submit(p_id text,p_bundle jsonb)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_research');
 IF p_bundle->>'schema' IS DISTINCT FROM 'frozen-confirmation/1'OR pg_column_size(p_bundle)>131072 THEN RAISE EXCEPTION 'invalid frozen request envelope';END IF;
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.families f WHERE f.id=p_bundle->>'family_id'AND f.definition->>'trial_manifest_id'=p_bundle->>'search_manifest_id'AND f.definition->>'external_history_id'=p_bundle->>'declared_external_history_id')THEN RAISE EXCEPTION 'frozen search/external-history family differs';END IF;
 INSERT INTO quant_validation_private.requests(id,bundle,family_id,partition_id,policy_id)VALUES(p_id,p_bundle,p_bundle->>'family_id',p_bundle->>'partition_id',p_bundle->>'policy_id')ON CONFLICT DO NOTHING;
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.requests WHERE id=p_id AND bundle=p_bundle AND author=session_user)THEN RAISE EXCEPTION 'immutable request identity conflict';END IF;
END$$;
CREATE FUNCTION quant_validation.review_request(p_id text)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE answer jsonb;BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validation_operator');
 SELECT jsonb_build_object('request',r.bundle,'author',r.author,'policy',p.payload,'policy_author',p.author,'family',f.definition,'partition_id',d.id,'cohort_id',d.cohort_id,'source_snapshot_id',d.payload->>'source_snapshot_id','previous_exposure_attestation',d.payload->>'previous_exposure_attestation')INTO answer FROM quant_validation_private.requests r JOIN quant_validation_private.policies p ON p.id=r.policy_id JOIN quant_validation_private.families f ON f.id=r.family_id JOIN quant_validation_private.partitions d ON d.id=r.partition_id WHERE r.id=p_id;
 RETURN answer;
END$$;
CREATE FUNCTION quant_validation.approve_request(p_id text,p_review text)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validation_operator');
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.requests r JOIN quant_validation_private.policy_approvals a ON a.policy_id=r.policy_id WHERE r.id=p_id AND r.author<>session_user)THEN RAISE EXCEPTION 'independent request and policy review required';END IF;
 INSERT INTO quant_validation_private.request_approvals(request_id,review_reference)VALUES(p_id,p_review)ON CONFLICT DO NOTHING;
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.request_approvals WHERE request_id=p_id AND reviewer=session_user AND review_reference=p_review)THEN RAISE EXCEPTION 'immutable candidate review conflict';END IF;
END$$;

CREATE FUNCTION quant_validation.reserve(p_id text,p_seconds integer)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE r record;previous record;BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validator');
 IF p_seconds NOT BETWEEN 1 AND 900 THEN RAISE EXCEPTION 'bounded disclosure lease required';END IF;
 -- Serializes both family and overlapping-cohort debits. Never releases a debit.
 PERFORM pg_advisory_xact_lock(71715561298331);
 SELECT * INTO previous FROM quant_validation_private.reservations WHERE request_id=p_id;
 IF FOUND THEN
  IF previous.state='completed' THEN RETURN jsonb_build_object('state','completed','request_id',p_id,'report',previous.coarse_report);END IF;
  RAISE EXCEPTION 'disclosure already spent; crashed or unfinished access cannot retry';
 END IF;
 SELECT q.*,p.cohort_id INTO r FROM quant_validation_private.requests q JOIN quant_validation_private.partitions p ON p.id=q.partition_id JOIN quant_validation_private.policy_approvals a ON a.policy_id=q.policy_id JOIN quant_validation_private.request_approvals b ON b.request_id=q.id WHERE q.id=p_id;
 IF NOT FOUND OR EXISTS(SELECT 1 FROM quant_validation_private.cancellations WHERE request_id=p_id)THEN RAISE EXCEPTION 'approved uncancelled disclosure required';END IF;
 IF EXISTS(SELECT 1 FROM quant_validation_private.reservations WHERE family_id=r.family_id OR cohort_id=r.cohort_id)THEN RAISE EXCEPTION 'information family or overlapping cohort disclosure already spent';END IF;
 INSERT INTO quant_validation_private.reservations(request_id,family_id,cohort_id,state,lease_until)VALUES(p_id,r.family_id,r.cohort_id,'reserved',clock_timestamp()+make_interval(secs=>p_seconds));
 INSERT INTO quant_validation_private.audit(action,request_id)VALUES('disclosure_reserved_before_private_read',p_id);
 RETURN jsonb_build_object('state','reserved','request_id',p_id,'fence',1);
END$$;
CREATE FUNCTION quant_validation.read_reserved(p_id text,p_fence bigint)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE answer jsonb;BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validator');
 UPDATE quant_validation_private.reservations SET state='reading',read_at=clock_timestamp() WHERE request_id=p_id AND owner=session_user AND fence=p_fence AND state='reserved'AND lease_until>clock_timestamp()AND NOT EXISTS(SELECT 1 FROM quant_validation_private.cancellations WHERE request_id=p_id);
 IF NOT FOUND THEN RAISE EXCEPTION 'spent, cancelled, or stale disclosure fence';END IF;
 SELECT jsonb_build_object('request',r.bundle,'policy',p.payload,'private_payload',d.payload,'calibration',(SELECT c.payload FROM quant_validation_private.calibrations c WHERE c.payload->>'policy_id'=r.policy_id AND c.payload->>'runner_id'=r.bundle->>'runner_id'AND c.payload->>'evidence_manifest_id'=p.payload->>'calibration_evidence_id' ORDER BY c.id LIMIT 1))INTO answer FROM quant_validation_private.requests r JOIN quant_validation_private.policies p ON p.id=r.policy_id JOIN quant_validation_private.partitions d ON d.id=r.partition_id WHERE r.id=p_id;
 INSERT INTO quant_validation_private.audit(action,request_id)VALUES('private_input_released_once',p_id);
 RETURN answer;
END$$;
CREATE FUNCTION quant_validation.finish_reserved(p_id text,p_fence bigint,p_report jsonb)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE b jsonb;coarse jsonb;BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validator');
 SELECT bundle INTO b FROM quant_validation_private.requests WHERE id=p_id;
 IF p_report->>'schema' IS DISTINCT FROM 'confirmation-report/1'OR p_report->>'request_id' IS DISTINCT FROM p_id OR p_report->>'policy_id' IS DISTINCT FROM b->>'policy_id'OR p_report->>'runner_id' IS DISTINCT FROM b->>'runner_id'OR p_report->>'live_eligible' IS DISTINCT FROM 'false'OR COALESCE(p_report->>'outcome','')NOT IN('INVALID','INCONCLUSIVE','FAIL','QUALIFIED_FOR_BOUNDED_RESEARCH_CLAIM')OR pg_column_size(p_report)>131072 THEN RAISE EXCEPTION 'fixed confirmation report envelope required';END IF;
 IF (p_report->>'qualified_for_bounded_research_claim')::boolean IS DISTINCT FROM (p_report->>'outcome'='QUALIFIED_FOR_BOUNDED_RESEARCH_CLAIM')THEN RAISE EXCEPTION 'inconsistent confirmation outcome';END IF;
 IF p_report->>'outcome'='QUALIFIED_FOR_BOUNDED_RESEARCH_CLAIM'AND(p_report->>'calibration_qualified' IS DISTINCT FROM 'true'OR NOT EXISTS(SELECT 1 FROM quant_validation_private.calibrations c JOIN quant_validation_private.policies p ON p.id=b->>'policy_id' WHERE c.payload->>'policy_id'=p.id AND c.payload->>'runner_id'=b->>'runner_id'AND c.payload->>'evidence_manifest_id'=p.payload->>'calibration_evidence_id'))THEN RAISE EXCEPTION 'qualification lacks matching independently reviewed calibration';END IF;
 coarse=jsonb_build_object('schema','coarse-confirmation/1','request_id',p_id,'policy_id',b->>'policy_id','runner_id',b->>'runner_id','outcome',p_report->>'outcome','qualified_for_bounded_research_claim',(p_report->>'qualified_for_bounded_research_claim')::boolean,'calibration_qualified',(p_report->>'calibration_qualified')::boolean,'live_eligible',false,'reason',p_report->>'reason');
 UPDATE quant_validation_private.reservations SET state='completed',report=p_report,coarse_report=coarse,completed_at=clock_timestamp()WHERE request_id=p_id AND owner=session_user AND fence=p_fence AND state='reading'AND lease_until>clock_timestamp()AND NOT EXISTS(SELECT 1 FROM quant_validation_private.cancellations WHERE request_id=p_id);
 IF NOT FOUND THEN
  IF EXISTS(SELECT 1 FROM quant_validation_private.reservations WHERE request_id=p_id AND owner=session_user AND fence=p_fence AND state='completed'AND report=p_report)THEN RETURN coarse;END IF;
  RAISE EXCEPTION 'cancelled, spent, stale, or conflicting confirmation result';
 END IF;
 INSERT INTO quant_validation_private.audit(action,request_id)VALUES('immutable_confirmation_report',p_id);
 RETURN coarse;
END$$;
CREATE FUNCTION quant_validation.cancel(p_id text,p_reason text)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validation_operator');
 PERFORM 1 FROM quant_validation_private.reservations WHERE request_id=p_id FOR UPDATE;
 IF EXISTS(SELECT 1 FROM quant_validation_private.reservations WHERE request_id=p_id AND state='completed')THEN RAISE EXCEPTION 'completed disclosure cannot be cancelled';END IF;
 INSERT INTO quant_validation_private.cancellations(request_id,reason)VALUES(p_id,p_reason)ON CONFLICT DO NOTHING;
 UPDATE quant_validation_private.reservations SET state='cancelled'WHERE request_id=p_id AND state IN('reserved','reading');
 INSERT INTO quant_validation_private.audit(action,request_id)VALUES('confirmation_cancelled_budget_retained',p_id);
END$$;
CREATE FUNCTION quant_validation.status(p_id text)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE answer jsonb;BEGIN
 IF session_user NOT IN('kerrco_research','kerrco_validation_operator','kerrco_validator')THEN RAISE EXCEPTION 'authenticated session identity denied' USING ERRCODE='42501';END IF;
 SELECT jsonb_build_object('request_id',q.id,'state',CASE WHEN c.request_id IS NOT NULL THEN 'cancelled'WHEN r.request_id IS NULL THEN 'awaiting_disclosure'WHEN r.state IN('reserved','reading')AND r.lease_until<=clock_timestamp()THEN 'spent_expired'ELSE r.state END,'report',r.coarse_report)INTO answer FROM quant_validation_private.requests q LEFT JOIN quant_validation_private.reservations r ON r.request_id=q.id LEFT JOIN quant_validation_private.cancellations c ON c.request_id=q.id WHERE q.id=p_id AND(session_user<>'kerrco_research'OR q.author=session_user);
 RETURN answer;
END$$;

REVOKE ALL ON ALL TABLES IN SCHEMA quant_validation_private FROM PUBLIC;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA quant_validation_private FROM PUBLIC;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA quant_validation_private,quant_validation FROM PUBLIC;
-- Provisioning grants only these entry points to the exact authenticated logins.
-- No runtime role is granted private-schema usage or direct table privileges.
