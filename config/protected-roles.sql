\set ON_ERROR_STOP on
DO $$BEGIN IF current_database()<>'kerrco_quant_protected' THEN RAISE EXCEPTION 'Protected database identity mismatch';END IF;END$$;
GRANT USAGE ON SCHEMA quant_validation TO kerrco_research,kerrco_validation_operator,kerrco_validator;
GRANT EXECUTE ON FUNCTION quant_validation.propose_policy(text,jsonb),quant_validation.submit(text,jsonb),quant_validation.status(text) TO kerrco_research;
GRANT EXECUTE ON FUNCTION quant_validation.register_family(text,jsonb),quant_validation.register_partition(text,text,jsonb),quant_validation.register_alias(text,text),quant_validation.approve_policy(text,text),quant_validation.approve_calibration(text,jsonb,text),quant_validation.approve_request(text,text),quant_validation.cancel(text,text),quant_validation.review_request(text),quant_validation.status(text) TO kerrco_validation_operator;
GRANT EXECUTE ON FUNCTION quant_validation.preflight_runner(text,text),quant_validation.reserve(text,integer),quant_validation.read_reserved(text,bigint),quant_validation.finish_reserved(text,bigint,jsonb),quant_validation.status(text) TO kerrco_validator;
-- Runtime principals never receive private schema usage, table access, ownership,
-- schema creation, role membership, or membership in the administrator identity.
REVOKE ALL ON SCHEMA quant_validation_private FROM PUBLIC,kerrco_research,kerrco_web,kerrco_ingest,kerrco_validation_operator,kerrco_validator;
REVOKE ALL ON ALL TABLES IN SCHEMA quant_validation_private FROM PUBLIC,kerrco_research,kerrco_web,kerrco_ingest,kerrco_validation_operator,kerrco_validator;
REVOKE ALL ON ALL SEQUENCES IN SCHEMA quant_validation_private FROM PUBLIC,kerrco_research,kerrco_web,kerrco_ingest,kerrco_validation_operator,kerrco_validator;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA quant_validation_private FROM PUBLIC,kerrco_research,kerrco_web,kerrco_ingest,kerrco_validation_operator,kerrco_validator;
-- Action review is an operator attestation over acquired public research data;
-- it has no protected-confirmation or live-capital authority.
GRANT USAGE ON SCHEMA quant TO kerrco_validation_operator;
GRANT SELECT ON quant.datasets,quant.acquisitions,quant.acquisition_pages,quant.action_evidence TO kerrco_validation_operator;
GRANT EXECUTE ON FUNCTION quant.review_action_evidence(text,text,jsonb) TO kerrco_validation_operator;
REVOKE ALL ON SCHEMA quant_validation_private FROM kerrco_broker,kerrco_model,kerrco_source;
REVOKE ALL ON ALL TABLES IN SCHEMA quant_validation_private FROM kerrco_broker,kerrco_model,kerrco_source;
REVOKE ALL ON ALL FUNCTIONS IN SCHEMA quant_validation_private FROM kerrco_broker,kerrco_model,kerrco_source;
GRANT SELECT ON quant.gate_proposals,quant.gate_reviews,quant.data_restrictions,quant.restriction_resolutions,quant.catalog_snapshots TO kerrco_validation_operator;
GRANT EXECUTE ON FUNCTION quant.review_phase_gate(text,text,jsonb),quant.resolve_restriction(text,text,jsonb)TO kerrco_validation_operator;
GRANT SELECT,INSERT ON quant.execution_authority_keys,quant.execution_authority_receipts,quant.execution_grants TO kerrco_validation_operator;
GRANT UPDATE(enabled)ON quant.execution_authority_keys TO kerrco_validation_operator;

GRANT SELECT,INSERT ON quant.budget_accounts TO kerrco_validation_operator;
GRANT EXECUTE ON FUNCTION quant_validation.execution_status(text)TO kerrco_validation_operator;
GRANT SELECT ON quant.execution_definitions,quant.execution_events,quant.execution_heads,quant.portfolio_definitions,quant.portfolio_events,quant.portfolio_heads TO kerrco_validation_operator;
GRANT EXECUTE ON FUNCTION quant.execution_portfolio_access(text)TO kerrco_validation_operator;
GRANT EXECUTE ON FUNCTION quant.ai_source_for_review(text),quant.approve_ai_source(text,text,jsonb,text,text,bigint,bigint,text),quant.revoke_ai_source(text,text,text,text)TO kerrco_validation_operator;
GRANT EXECUTE ON FUNCTION quant.approve_model_request(text,text,jsonb,text,text,bigint,bigint,text),quant.revoke_model_request(text,text,text,text)TO kerrco_validation_operator;
