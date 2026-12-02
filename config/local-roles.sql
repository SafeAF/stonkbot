\set ON_ERROR_STOP on
DO $$ BEGIN IF current_database() NOT LIKE 'kerrco_quant_%' THEN RAISE EXCEPTION 'Unrelated database'; END IF; END $$;
DO $$BEGIN IF NOT EXISTS(SELECT 1 FROM pg_roles WHERE rolname='kerrco_research')THEN CREATE ROLE kerrco_research LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION NOBYPASSRLS;END IF;IF NOT EXISTS(SELECT 1 FROM pg_roles WHERE rolname='kerrco_web')THEN CREATE ROLE kerrco_web LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION NOBYPASSRLS;END IF;END$$;
DO $$BEGIN IF EXISTS(SELECT 1 FROM pg_roles WHERE rolname IN('kerrco_research','kerrco_web')AND(rolsuper OR rolcreatedb OR rolcreaterole OR rolreplication OR rolbypassrls))OR pg_has_role('kerrco_research','kerrco_admin','MEMBER')OR pg_has_role('kerrco_web','kerrco_admin','MEMBER')THEN RAISE EXCEPTION 'Unsafe local runtime role flags or administrator membership';END IF;END$$;
DO $$BEGIN IF NOT EXISTS(SELECT 1 FROM pg_roles WHERE rolname='kerrco_ingest')THEN CREATE ROLE kerrco_ingest LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION NOBYPASSRLS;END IF;END$$;
REVOKE CREATE ON SCHEMA public FROM PUBLIC;
SELECT format('REVOKE CREATE,TEMPORARY ON DATABASE %I FROM PUBLIC',current_database()) \gexec
GRANT USAGE ON SCHEMA quant TO kerrco_research;
GRANT SELECT,INSERT ON quant.datasets,quant.strategies,quant.hypotheses,quant.sources,quant.findings,quant.experiments,quant.attempts,quant.jobs,quant.job_attempts,quant.budget_reservations,quant.audit TO kerrco_research;
GRANT SELECT ON quant.budget_accounts TO kerrco_research;
GRANT UPDATE(status)ON quant.experiments TO kerrco_research;
GRANT UPDATE(state,result,error,ended_at)ON quant.attempts TO kerrco_research;
GRANT UPDATE(state,priority,available_at,deadline,lease_until,lease_owner,fence,attempt_count,error)ON quant.jobs TO kerrco_research;
GRANT UPDATE(state,ended_at,error)ON quant.job_attempts TO kerrco_research;
GRANT UPDATE(state,actual_microusd)ON quant.budget_reservations TO kerrco_research;
GRANT UPDATE(spent_microusd,reserved_microusd)ON quant.budget_accounts TO kerrco_research;
GRANT USAGE ON SEQUENCE quant.audit_event_id_seq TO kerrco_research;
GRANT USAGE ON SCHEMA quant_public TO kerrco_research,kerrco_web;
GRANT SELECT ON quant_public.dashboard,quant_public.experiments,quant_public.accepted_artifacts,quant_public.knowledge TO kerrco_research,kerrco_web;

GRANT USAGE ON SCHEMA quant TO kerrco_ingest;
GRANT SELECT,INSERT ON quant.datasets,quant.audit,quant.acquisition_pages,quant.acquisitions TO kerrco_ingest;
GRANT UPDATE(state,cursor,requests_used,bytes_received,lease_owner,lease_until,fence,output_hash,failure,updated_at) ON quant.acquisitions TO kerrco_ingest;
GRANT USAGE ON SEQUENCE quant.audit_event_id_seq TO kerrco_ingest;
GRANT USAGE ON SCHEMA quant_public TO kerrco_ingest;
GRANT SELECT,INSERT ON quant.portfolio_definitions,quant.portfolio_heads,quant.portfolio_events TO kerrco_research;
GRANT UPDATE(version,snapshot_hash,snapshot,updated_at) ON quant.portfolio_heads TO kerrco_research;
GRANT SELECT ON quant_public.acquisitions,quant_public.portfolios TO kerrco_research,kerrco_web;
GRANT SELECT ON quant_public.acquisitions TO kerrco_ingest;
DO $$BEGIN IF EXISTS(SELECT 1 FROM pg_roles WHERE rolname='kerrco_ingest'AND(rolsuper OR rolcreatedb OR rolcreaterole OR rolreplication OR rolbypassrls))OR pg_has_role('kerrco_ingest','kerrco_admin','MEMBER') THEN RAISE EXCEPTION 'Unsafe ingest role flags or membership';END IF;END$$;
GRANT SELECT ON quant.feed_provider_budgets TO kerrco_ingest;
GRANT SELECT,INSERT ON quant.market_stream_plans,quant.market_stream_frames,quant.market_stream_endings TO kerrco_ingest;
GRANT SELECT ON quant.market_stream_attempts TO kerrco_ingest;
GRANT SELECT ON quant.market_stream_plans,quant.market_stream_attempts,quant.market_stream_frames,quant.market_stream_endings TO kerrco_research;
GRANT SELECT,INSERT ON quant.observed_replay_plans,quant.observed_replay_results TO kerrco_research;
GRANT EXECUTE ON FUNCTION quant.reserve_market_stream(text,text) TO kerrco_ingest;
GRANT EXECUTE ON FUNCTION quant.reserve_feed_request(text,text,bigint) TO kerrco_ingest;
-- Public acquired-data provenance supports explicit action evidence preparation.
GRANT SELECT ON quant.acquisitions,quant.acquisition_pages,quant.action_evidence TO kerrco_research;
-- Additional process capabilities. Their credentials and filesystem mounts are
-- supplied only by the protected launcher; the development profile has no keys.
DO $$DECLARE n text;BEGIN FOREACH n IN ARRAY ARRAY['kerrco_broker','kerrco_model','kerrco_source']LOOP
 IF NOT EXISTS(SELECT 1 FROM pg_roles WHERE rolname=n)THEN EXECUTE format('CREATE ROLE %I LOGIN NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT NOREPLICATION NOBYPASSRLS',n);END IF;
 IF EXISTS(SELECT 1 FROM pg_roles WHERE rolname=n AND(rolsuper OR rolcreatedb OR rolcreaterole OR rolreplication OR rolbypassrls))OR pg_has_role(n,'kerrco_admin','MEMBER')THEN RAISE EXCEPTION 'Unsafe capability role';END IF;
END LOOP;END$$;
GRANT SELECT,INSERT ON quant.catalog_snapshots,quant.gate_proposals,quant.data_restrictions TO kerrco_research;
GRANT SELECT ON quant.gate_reviews,quant.restriction_resolutions TO kerrco_research;
GRANT SELECT,INSERT ON quant.research_campaigns,quant.research_schedules,quant.research_schedule_attempts,quant.research_events,quant.research_trial_owners TO kerrco_research;
GRANT SELECT ON quant.research_model_calls TO kerrco_research;
GRANT UPDATE(state,report)ON quant.research_campaigns TO kerrco_research;
GRANT UPDATE(state,attempts,lease_owner,lease_until,fence,cancellation_revision,error)ON quant.research_schedules TO kerrco_research;
GRANT UPDATE(state,ended_at,detail)ON quant.research_schedule_attempts TO kerrco_research;
GRANT USAGE ON SEQUENCE quant.research_events_id_seq TO kerrco_research;
GRANT SELECT,INSERT ON quant.evidence_artifacts,quant.evidence_calibration_plans,quant.evidence_world_reservations,quant.evidence_calibration_executions,quant.evidence_calibration_reports,quant.evidence_monitor_plans,quant.evidence_monitor_events TO kerrco_research;
GRANT SELECT ON quant_public.catalog,quant_public.phase_gates,quant_public.active_restrictions,quant_public.research_campaigns,quant_public.research_schedules TO kerrco_research,kerrco_web;
GRANT SELECT ON quant_public.research_model_calls TO kerrco_research;
REVOKE ALL ON quant_public.research_model_calls FROM kerrco_web;
GRANT USAGE ON SCHEMA quant,quant_public TO kerrco_broker,kerrco_model,kerrco_source;
GRANT SELECT,INSERT ON quant.research_model_calls,quant.budget_reservations TO kerrco_model;
GRANT SELECT ON quant.budget_accounts TO kerrco_model;
REVOKE INSERT ON quant.budget_accounts FROM kerrco_model;
GRANT UPDATE(state,actual_microusd,response,ended_at)ON quant.research_model_calls TO kerrco_model;
GRANT UPDATE(reserved_microusd,spent_microusd)ON quant.budget_accounts TO kerrco_model;
GRANT UPDATE(state,actual_microusd)ON quant.budget_reservations TO kerrco_model;
GRANT SELECT ON quant_public.ai_sources TO kerrco_model;
GRANT SELECT,INSERT ON quant.evidence_artifacts,quant.evidence_source_requests TO kerrco_source;
GRANT SELECT,INSERT ON quant.execution_definitions,quant.execution_events,quant.execution_heads TO kerrco_broker;
GRANT UPDATE(version,snapshot_hash,snapshot,portfolio_version,portfolio_snapshot_hash,updated_at)ON quant.execution_heads TO kerrco_broker;
GRANT SELECT ON quant.execution_authority_keys,quant.execution_authority_receipts,quant.execution_grants,quant.catalog_snapshots TO kerrco_broker;
GRANT SELECT ON quant_public.active_restrictions TO kerrco_broker;
GRANT SELECT,INSERT ON quant.portfolio_definitions,quant.portfolio_heads,quant.portfolio_events TO kerrco_broker;
GRANT UPDATE(version,snapshot_hash,snapshot,updated_at)ON quant.portfolio_heads TO kerrco_broker;
GRANT EXECUTE ON FUNCTION quant.execution_portfolio_access(text)TO kerrco_research,kerrco_broker;

GRANT SELECT ON quant_public.program_campaigns,quant_public.program_schedules,quant_public.program_model_calls,quant_public.program_model_budgets,quant_public.program_catalog,quant_public.program_gates,quant_public.program_restrictions,quant_public.program_evidence,quant_public.program_monitors,quant_public.program_execution,quant_public.program_incidents TO kerrco_web,kerrco_research;

REVOKE ALL ON quant_public.research_campaigns,quant_public.research_schedules FROM kerrco_web;
REVOKE ALL ON quant.research_campaigns FROM kerrco_model;
GRANT SELECT(id,state)ON quant.research_campaigns TO kerrco_model;
REVOKE ALL ON quant_public.program_campaigns FROM kerrco_model;
GRANT USAGE ON SCHEMA quant_validation TO kerrco_broker;
GRANT EXECUTE ON FUNCTION quant_validation.execution_status(text)TO kerrco_broker;
DO $$BEGIN IF EXISTS(SELECT 1 FROM pg_roles WHERE rolname='kerrco_validation_operator')THEN
 GRANT USAGE ON SCHEMA quant,quant_validation TO kerrco_validation_operator;
 GRANT SELECT ON quant.execution_definitions,quant.execution_events,quant.execution_heads,quant.portfolio_definitions,quant.portfolio_events,quant.portfolio_heads TO kerrco_validation_operator;
 GRANT EXECUTE ON FUNCTION quant.execution_portfolio_access(text),quant_validation.execution_status(text)TO kerrco_validation_operator;
END IF;END$$;
GRANT EXECUTE ON FUNCTION quant.model_source(text,bigint)TO kerrco_model;
GRANT EXECUTE ON FUNCTION quant.approved_model_request(text,jsonb,text,bigint)TO kerrco_model;
DO $$BEGIN IF EXISTS(SELECT 1 FROM pg_roles WHERE rolname='kerrco_validation_operator')THEN
 GRANT EXECUTE ON FUNCTION quant.ai_source_for_review(text),quant.approve_ai_source(text,text,jsonb,text,text,bigint,bigint,text),quant.revoke_ai_source(text,text,text,text)TO kerrco_validation_operator;
 GRANT EXECUTE ON FUNCTION quant.approve_model_request(text,text,jsonb,text,text,bigint,bigint,text),quant.revoke_model_request(text,text,text,text)TO kerrco_validation_operator;
END IF;END$$;

GRANT SELECT,INSERT ON quant.prospective_plans,quant.prospective_ticks,quant.prospective_endings TO kerrco_research;
GRANT SELECT ON quant.paper_stream_plans,quant.paper_stream_attempts,quant.paper_stream_preflights,quant.paper_stream_frames,quant.paper_stream_endings,quant.paper_stream_recovery_links,quant.paper_stream_handoffs TO kerrco_broker;
GRANT INSERT ON quant.paper_stream_plans,quant.paper_stream_preflights,quant.paper_stream_frames,quant.paper_stream_endings,quant.paper_stream_recovery_links,quant.paper_stream_handoffs TO kerrco_broker;
GRANT EXECUTE ON FUNCTION quant.reserve_paper_stream(text,text) TO kerrco_broker;

GRANT EXECUTE ON FUNCTION quant.valid_prospective_shape(jsonb) TO kerrco_research;
