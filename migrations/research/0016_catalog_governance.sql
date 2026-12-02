CREATE TABLE quant.catalog_snapshots(id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),object_hash text NOT NULL UNIQUE CHECK(object_hash~'^[0-9a-f]{64}$'),document jsonb NOT NULL CHECK(pg_column_size(document)<=16777216),actor name NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant.gate_proposals(id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),phase integer NOT NULL CHECK(phase BETWEEN 0 AND 8),scope text NOT NULL CHECK(scope IN('software','scientific','capital')),definition jsonb NOT NULL CHECK(pg_column_size(definition)<=1048576),actor name NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant.gate_reviews(id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),proposal_id text NOT NULL REFERENCES quant.gate_proposals(id),outcome text NOT NULL CHECK(outcome IN('approved','rejected','inconclusive')),document jsonb NOT NULL CHECK(pg_column_size(document)<=1048576),actor name NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant.data_restrictions(restriction_id text PRIMARY KEY CHECK(restriction_id~'^[0-9a-f]{64}$'),subject_id text NOT NULL CHECK(subject_id~'^[0-9a-f]{64}$'),reason text NOT NULL,blocking boolean NOT NULL,document jsonb NOT NULL CHECK(pg_column_size(document)<=1048576),actor name NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE TABLE quant.restriction_resolutions(id text PRIMARY KEY CHECK(id~'^[0-9a-f]{64}$'),restriction_id text NOT NULL UNIQUE REFERENCES quant.data_restrictions(restriction_id),document jsonb NOT NULL CHECK(pg_column_size(document)<=1048576),actor name NOT NULL DEFAULT session_user,created_at timestamptz NOT NULL DEFAULT clock_timestamp());
CREATE FUNCTION quant.governance_actor()RETURNS trigger LANGUAGE plpgsql AS $$BEGIN NEW.actor:=session_user;RETURN NEW;END$$;
DO $$DECLARE t text;BEGIN FOREACH t IN ARRAY ARRAY['catalog_snapshots','gate_proposals','gate_reviews','data_restrictions','restriction_resolutions'] LOOP
 EXECUTE format('CREATE TRIGGER %I BEFORE UPDATE OR DELETE ON quant.%I FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation()','immutable_'||t,t);
 EXECUTE format('CREATE TRIGGER %I BEFORE INSERT ON quant.%I FOR EACH ROW EXECUTE FUNCTION quant.governance_actor()','actor_'||t,t);
 EXECUTE format('REVOKE ALL ON quant.%I FROM PUBLIC',t);
END LOOP;END$$;
CREATE FUNCTION quant.review_phase_gate(p_id text,p_proposal text,p_document jsonb)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE p quant.gate_proposals%ROWTYPE;old jsonb;n integer;
BEGIN
 IF session_user<>'kerrco_validation_operator' THEN RAISE EXCEPTION 'actual independent operator login required';END IF;
 SELECT *INTO p FROM quant.gate_proposals WHERE id=p_proposal;
 IF NOT FOUND OR p.actor=session_user THEN RAISE EXCEPTION 'reviewer cannot approve an absent or self-authored proposal';END IF;
 IF p_id IS NULL OR p_id!~'^[0-9a-f]{64}$' OR p_document->>'schema'IS DISTINCT FROM'phase-gate-review/1' OR p_document->>'proposal_id'IS DISTINCT FROM p_proposal OR p_document->>'outcome'NOT IN('approved','rejected','inconclusive') THEN RAISE EXCEPTION 'invalid phase review';END IF;
 IF p_document->>'outcome'='approved' AND p.scope<>'software' THEN RAISE EXCEPTION 'this recorder cannot manufacture scientific or human capital acceptance';END IF;
 SELECT document INTO old FROM quant.gate_reviews WHERE id=p_id;
 IF FOUND THEN IF old<>p_document THEN RAISE EXCEPTION 'review identity conflict';END IF;RETURN;END IF;
 INSERT INTO quant.gate_reviews(id,proposal_id,outcome,document)VALUES(p_id,p_proposal,p_document->>'outcome',p_document)ON CONFLICT(id)DO NOTHING;
 GET DIAGNOSTICS n=ROW_COUNT;
 IF n=0 THEN SELECT document INTO old FROM quant.gate_reviews WHERE id=p_id;IF old<>p_document THEN RAISE EXCEPTION 'review identity conflict';END IF;RETURN;END IF;
 INSERT INTO quant.audit(action,entity_id,detail)VALUES('phase_gate_reviewed',p_id,jsonb_build_object('proposal',p_proposal,'scope',p.scope,'outcome',p_document->>'outcome','actor',session_user));
END$$;
CREATE FUNCTION quant.resolve_restriction(p_id text,p_restriction text,p_document jsonb)RETURNS void LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE r quant.data_restrictions%ROWTYPE;old quant.restriction_resolutions%ROWTYPE;n integer;
BEGIN
 IF session_user<>'kerrco_validation_operator' THEN RAISE EXCEPTION 'actual operator login required for restriction resolution';END IF;
 SELECT *INTO r FROM quant.data_restrictions WHERE restriction_id=p_restriction;
 IF NOT FOUND OR r.actor=session_user THEN RAISE EXCEPTION 'resolution cannot be self-authored or refer to an absent restriction';END IF;
 IF p_id IS NULL OR p_id!~'^[0-9a-f]{64}$' OR p_document->>'schema'IS DISTINCT FROM'restriction-resolution/1' OR p_document->>'restriction_id'IS DISTINCT FROM p_restriction OR COALESCE(p_document->>'reason','')='' OR COALESCE(p_document->>'evidence_hash','')!~'^[0-9a-f]{64}$' THEN RAISE EXCEPTION 'invalid resolution evidence';END IF;
 SELECT *INTO old FROM quant.restriction_resolutions WHERE restriction_id=p_restriction;
 IF FOUND THEN IF old.id<>p_id OR old.document<>p_document THEN RAISE EXCEPTION 'restriction already resolved by different evidence';END IF;RETURN;END IF;
 INSERT INTO quant.restriction_resolutions(id,restriction_id,document)VALUES(p_id,p_restriction,p_document)ON CONFLICT(restriction_id)DO NOTHING;
 GET DIAGNOSTICS n=ROW_COUNT;
 IF n=0 THEN SELECT *INTO old FROM quant.restriction_resolutions WHERE restriction_id=p_restriction;IF old.id<>p_id OR old.document<>p_document THEN RAISE EXCEPTION 'restriction already resolved by different evidence';END IF;RETURN;END IF;
 INSERT INTO quant.audit(action,entity_id,detail)VALUES('restriction_resolved',p_id,jsonb_build_object('restriction',p_restriction,'actor',session_user));
END$$;
REVOKE ALL ON FUNCTION quant.review_phase_gate(text,text,jsonb),quant.resolve_restriction(text,text,jsonb),quant.governance_actor()FROM PUBLIC;
CREATE VIEW quant_public.active_restrictions AS SELECT r.*FROM quant.data_restrictions r WHERE NOT EXISTS(SELECT 1 FROM quant.restriction_resolutions s WHERE s.restriction_id=r.restriction_id);
CREATE VIEW quant_public.catalog AS SELECT id,object_hash,document->>'source_reference'AS source_reference,document->>'availability_basis'AS availability_basis,jsonb_array_length(document->'instruments')AS instruments,actor,created_at FROM quant.catalog_snapshots;
CREATE VIEW quant_public.phase_gates AS SELECT p.id,p.phase,p.scope,p.definition,p.actor,p.created_at,COALESCE((SELECT jsonb_agg(jsonb_build_object('id',r.id,'outcome',r.outcome,'actor',r.actor,'created_at',r.created_at)ORDER BY r.created_at,r.id)FROM quant.gate_reviews r WHERE r.proposal_id=p.id),'[]'::jsonb)AS reviews FROM quant.gate_proposals p;
