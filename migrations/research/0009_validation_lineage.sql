-- An information family's debit follows the entire declared undirected lineage,
-- including ancestors/descendants and links registered after a prior debit.
CREATE FUNCTION quant_validation_private.family_closure(p_family text)RETURNS SETOF text LANGUAGE plpgsql STABLE SET search_path=pg_catalog AS $$BEGIN
 IF (SELECT count(*)FROM quant_validation_private.families)>2048 OR(SELECT COALESCE(sum(jsonb_array_length(definition->'related_family_ids')),0)FROM quant_validation_private.families)>16384 THEN RAISE EXCEPTION 'information-family graph review/resource bound exceeded';END IF;
 RETURN QUERY WITH RECURSIVE direct(a,b)AS(SELECT f.id,jsonb_array_elements_text(f.definition->'related_family_ids')FROM quant_validation_private.families f),edges(a,b)AS(SELECT a,b FROM direct UNION SELECT b,a FROM direct),linked(id)AS(SELECT p_family UNION SELECT e.b FROM edges e JOIN linked l ON e.a=l.id)SELECT id FROM linked;
END$$;
REVOKE ALL ON FUNCTION quant_validation_private.family_closure(text)FROM PUBLIC;

CREATE OR REPLACE FUNCTION quant_validation.register_family(p_id text,p_definition jsonb)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validation_operator');
 -- Serialize new lineage edges with every disclosure reservation.
 PERFORM pg_advisory_xact_lock(71715561298331);
 IF pg_column_size(p_definition)>131072 OR p_definition->>'schema'IS DISTINCT FROM'confirmation-family/1'OR jsonb_typeof(p_definition->'related_family_ids')IS DISTINCT FROM'array' THEN RAISE EXCEPTION 'invalid bounded family envelope';END IF;
 IF jsonb_array_length(p_definition->'related_family_ids')>256 OR EXISTS(SELECT 1 FROM jsonb_array_elements_text(p_definition->'related_family_ids')x WHERE x!~'^[0-9a-f]{64}$')THEN RAISE EXCEPTION 'invalid bounded family lineage';END IF;
 INSERT INTO quant_validation_private.families(id,definition)VALUES(p_id,p_definition)ON CONFLICT DO NOTHING;
 IF NOT EXISTS(SELECT 1 FROM quant_validation_private.families WHERE id=p_id AND definition=p_definition)THEN RAISE EXCEPTION 'immutable family identity conflict';END IF;
END$$;
CREATE OR REPLACE FUNCTION quant_validation.reserve(p_id text,p_seconds integer)RETURNS jsonb LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog AS $$DECLARE r record;previous record;BEGIN
 PERFORM quant_validation_private.require_actor('kerrco_validator');
 IF p_seconds NOT BETWEEN 1 AND 900 THEN RAISE EXCEPTION 'bounded disclosure lease required';END IF;
 PERFORM pg_advisory_xact_lock(71715561298331);
 SELECT * INTO previous FROM quant_validation_private.reservations WHERE request_id=p_id;
 IF FOUND THEN
  IF previous.state='completed' THEN RETURN jsonb_build_object('state','completed','request_id',p_id,'report',previous.coarse_report);END IF;
  RAISE EXCEPTION 'disclosure already spent; crashed or unfinished access cannot retry';
 END IF;
 SELECT q.*,p.cohort_id INTO r FROM quant_validation_private.requests q JOIN quant_validation_private.partitions p ON p.id=q.partition_id JOIN quant_validation_private.policy_approvals a ON a.policy_id=q.policy_id JOIN quant_validation_private.request_approvals b ON b.request_id=q.id WHERE q.id=p_id;
 IF NOT FOUND OR EXISTS(SELECT 1 FROM quant_validation_private.cancellations WHERE request_id=p_id)THEN RAISE EXCEPTION 'approved uncancelled disclosure required';END IF;
 IF EXISTS(SELECT 1 FROM quant_validation_private.reservations s WHERE s.cohort_id=r.cohort_id OR s.family_id IN(SELECT quant_validation_private.family_closure(r.family_id)))THEN RAISE EXCEPTION 'information-family lineage or overlapping cohort disclosure already spent';END IF;
 INSERT INTO quant_validation_private.reservations(request_id,family_id,cohort_id,state,lease_until)VALUES(p_id,r.family_id,r.cohort_id,'reserved',clock_timestamp()+make_interval(secs=>p_seconds));
 INSERT INTO quant_validation_private.audit(action,request_id)VALUES('disclosure_reserved_before_private_read',p_id);
 RETURN jsonb_build_object('state','reserved','request_id',p_id,'fence',1);
END$$;
