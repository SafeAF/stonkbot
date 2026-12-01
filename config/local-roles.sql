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
GRANT EXECUTE ON FUNCTION quant.reserve_feed_request(text,text,bigint) TO kerrco_ingest;
-- Public acquired-data provenance supports explicit action evidence preparation.
GRANT SELECT ON quant.acquisitions,quant.acquisition_pages,quant.action_evidence TO kerrco_research;
