-- Finite public research only. No private validator or execution grants.
CREATE TABLE quant.research_campaigns(
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'), structural_id text NOT NULL UNIQUE CHECK(structural_id ~ '^[0-9a-f]{64}$'),
 definition jsonb NOT NULL, experiment_ids jsonb NOT NULL CHECK(jsonb_typeof(experiment_ids)='array' AND jsonb_array_length(experiment_ids) BETWEEN 1 AND 32),
 principal text NOT NULL DEFAULT session_user, trial_slots_reserved integer NOT NULL CHECK(trial_slots_reserved BETWEEN 1 AND 32),
 job_attempt_slots_reserved integer NOT NULL CHECK(job_attempt_slots_reserved BETWEEN 3 AND 96),
 state text NOT NULL DEFAULT 'registered' CHECK(state IN('registered','scheduled','running','completed','failed','cancelled')),
 created_at timestamptz NOT NULL DEFAULT clock_timestamp(), report jsonb,
 CHECK(report IS NULL OR (report->>'qualified'='false' AND report->>'live_eligible'='false'))
);
CREATE TABLE quant.research_schedules(
 campaign_id text PRIMARY KEY REFERENCES quant.research_campaigns(id), policy jsonb NOT NULL,
 not_before timestamptz NOT NULL, deadline timestamptz NOT NULL, max_attempts integer NOT NULL CHECK(max_attempts BETWEEN 1 AND 3),
 max_pending_jobs integer NOT NULL CHECK(max_pending_jobs BETWEEN 0 AND 1000), max_store_bytes bigint NOT NULL CHECK(max_store_bytes BETWEEN 1024 AND 1099511627776),
 attempts integer NOT NULL DEFAULT 0 CHECK(attempts>=0 AND attempts<=max_attempts),
 state text NOT NULL DEFAULT 'queued' CHECK(state IN('queued','running','completed','failed','cancelled')),
 lease_owner text, lease_until timestamptz, fence bigint NOT NULL DEFAULT 0 CHECK(fence>=0),
 cancellation_revision bigint NOT NULL DEFAULT 0, error text,
 CHECK(deadline>not_before AND deadline<=not_before+interval '31 days'),
 CHECK((state='running' AND lease_owner IS NOT NULL AND lease_until IS NOT NULL) OR (state<>'running' AND lease_owner IS NULL AND lease_until IS NULL))
);
CREATE TABLE quant.research_trial_owners(experiment_id text PRIMARY KEY REFERENCES quant.experiments(id),campaign_id text NOT NULL REFERENCES quant.research_campaigns(id));
CREATE TABLE quant.research_schedule_attempts(
 campaign_id text NOT NULL REFERENCES quant.research_campaigns(id), fence bigint NOT NULL, worker text NOT NULL,
 cancellation_revision bigint NOT NULL, state text NOT NULL CHECK(state IN('running','completed','failed','expired','cancelled')),
 started_at timestamptz NOT NULL DEFAULT clock_timestamp(), ended_at timestamptz, detail jsonb,
 PRIMARY KEY(campaign_id,fence)
);
CREATE TABLE quant.research_events(
 id bigserial PRIMARY KEY, campaign_id text REFERENCES quant.research_campaigns(id), kind text NOT NULL,
 detail jsonb NOT NULL, principal text NOT NULL DEFAULT session_user, occurred_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE quant.research_model_calls(
 id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'), task_id text NOT NULL CHECK(task_id ~ '^[0-9a-f]{64}$'),
 definition jsonb NOT NULL, principal text NOT NULL DEFAULT session_user, reservation_ids jsonb NOT NULL,
 reserved_microusd bigint NOT NULL CHECK(reserved_microusd>=0), state text NOT NULL DEFAULT 'reserved' CHECK(state IN('reserved','unknown','completed','rejected')),
 actual_microusd bigint CHECK(actual_microusd>=0 AND actual_microusd<=reserved_microusd),
 response jsonb, created_at timestamptz NOT NULL DEFAULT clock_timestamp(), ended_at timestamptz,
 CHECK((state IN('reserved','unknown') AND actual_microusd IS NULL) OR state IN('completed','rejected'))
);
CREATE INDEX research_due ON quant.research_schedules(not_before,campaign_id) WHERE state IN('queued','running');
CREATE INDEX research_model_task ON quant.research_model_calls(task_id,created_at);
CREATE INDEX research_campaign_search ON quant.research_campaigns USING gin(to_tsvector('simple',definition::text));
CREATE FUNCTION quant.protect_research_campaign() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 IF TG_OP='DELETE' OR ROW(NEW.id,NEW.structural_id,NEW.definition,NEW.experiment_ids,NEW.principal,NEW.trial_slots_reserved,NEW.job_attempt_slots_reserved,NEW.created_at)
 IS DISTINCT FROM ROW(OLD.id,OLD.structural_id,OLD.definition,OLD.experiment_ids,OLD.principal,OLD.trial_slots_reserved,OLD.job_attempt_slots_reserved,OLD.created_at)
 OR OLD.state IN('completed','failed','cancelled') THEN RAISE EXCEPTION 'campaign definition/reservations/terminal evidence immutable'; END IF; RETURN NEW; END $$;
CREATE TRIGGER protect_research_campaign BEFORE UPDATE OR DELETE ON quant.research_campaigns FOR EACH ROW EXECUTE FUNCTION quant.protect_research_campaign();
CREATE FUNCTION quant.protect_research_schedule() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 IF TG_OP='DELETE' OR ROW(NEW.campaign_id,NEW.policy,NEW.not_before,NEW.deadline,NEW.max_attempts,NEW.max_pending_jobs,NEW.max_store_bytes)
 IS DISTINCT FROM ROW(OLD.campaign_id,OLD.policy,OLD.not_before,OLD.deadline,OLD.max_attempts,OLD.max_pending_jobs,OLD.max_store_bytes)
 OR NEW.attempts<OLD.attempts OR NEW.fence<OLD.fence OR NEW.cancellation_revision<OLD.cancellation_revision
 OR OLD.state IN('completed','failed','cancelled') THEN RAISE EXCEPTION 'finite schedule definition/consumption/terminal state immutable'; END IF; RETURN NEW; END $$;
CREATE TRIGGER protect_research_schedule BEFORE UPDATE OR DELETE ON quant.research_schedules FOR EACH ROW EXECUTE FUNCTION quant.protect_research_schedule();
CREATE FUNCTION quant.protect_research_model_call() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 IF TG_OP='DELETE' OR ROW(NEW.id,NEW.task_id,NEW.definition,NEW.principal,NEW.reservation_ids,NEW.reserved_microusd,NEW.created_at)
 IS DISTINCT FROM ROW(OLD.id,OLD.task_id,OLD.definition,OLD.principal,OLD.reservation_ids,OLD.reserved_microusd,OLD.created_at)
 OR OLD.state IN('completed','rejected') THEN RAISE EXCEPTION 'provider request/reservations/terminal response immutable'; END IF; RETURN NEW; END $$;
CREATE TRIGGER protect_research_model_call BEFORE UPDATE OR DELETE ON quant.research_model_calls FOR EACH ROW EXECUTE FUNCTION quant.protect_research_model_call();
CREATE TRIGGER immutable_research_event BEFORE UPDATE OR DELETE ON quant.research_events FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE TRIGGER immutable_research_trial_owner BEFORE UPDATE OR DELETE ON quant.research_trial_owners FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
CREATE FUNCTION quant.guard_campaign_enqueue() RETURNS trigger LANGUAGE plpgsql AS $$ DECLARE s text; BEGIN
 SELECT c.state INTO s FROM quant.research_trial_owners o JOIN quant.research_campaigns c ON c.id=o.campaign_id WHERE o.experiment_id=NEW.id FOR SHARE OF c;
 IF s IN('completed','failed','cancelled') THEN RAISE EXCEPTION 'terminal campaign cannot enqueue work'; END IF; RETURN NEW; END $$;
CREATE TRIGGER guard_campaign_enqueue BEFORE INSERT ON quant.jobs FOR EACH ROW EXECUTE FUNCTION quant.guard_campaign_enqueue();
CREATE FUNCTION quant.protect_research_schedule_attempt() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN
 IF TG_OP='DELETE' OR OLD.state<>'running' OR ROW(NEW.campaign_id,NEW.fence,NEW.worker,NEW.cancellation_revision,NEW.started_at)
 IS DISTINCT FROM ROW(OLD.campaign_id,OLD.fence,OLD.worker,OLD.cancellation_revision,OLD.started_at) THEN RAISE EXCEPTION 'schedule attempt history immutable'; END IF; RETURN NEW; END $$;
CREATE TRIGGER protect_research_schedule_attempt BEFORE UPDATE OR DELETE ON quant.research_schedule_attempts FOR EACH ROW EXECUTE FUNCTION quant.protect_research_schedule_attempt();
CREATE VIEW quant_public.research_campaigns WITH (security_barrier=true) AS
 SELECT id,created_at,jsonb_build_object('id',id,'structural_id',structural_id,'state',state,'question',definition->'plan'->'question','mode',definition->'plan'->'mode',
 'experiment_ids',experiment_ids,'trial_slots_reserved',trial_slots_reserved,'job_attempt_slots_reserved',job_attempt_slots_reserved,
 'report',report,'qualified',false,'live_eligible',false) AS record FROM quant.research_campaigns;
CREATE VIEW quant_public.research_schedules WITH (security_barrier=true) AS
 SELECT campaign_id,jsonb_build_object('campaign',campaign_id,'state',state,'not_before',not_before,'deadline',deadline,'attempts',attempts,'max_attempts',max_attempts,
 'fence',fence,'cancellation_revision',cancellation_revision,'error',error) AS record FROM quant.research_schedules;
CREATE VIEW quant_public.research_model_calls WITH (security_barrier=true) AS
 SELECT id,created_at,jsonb_build_object('id',id,'task_id',task_id,'provider',definition->'provider','model',definition->'model','state',state,
 'reserved_microusd',reserved_microusd,'actual_microusd',actual_microusd,'response',response,'qualified',false,'live_eligible',false) AS record FROM quant.research_model_calls;
REVOKE ALL ON quant.research_campaigns,quant.research_schedules,quant.research_schedule_attempts,quant.research_events,quant.research_model_calls,quant.research_trial_owners FROM PUBLIC;
REVOKE ALL ON FUNCTION quant.protect_research_campaign(),quant.protect_research_schedule(),quant.protect_research_model_call(),quant.protect_research_schedule_attempt(),quant.guard_campaign_enqueue() FROM PUBLIC;
REVOKE ALL ON quant_public.research_campaigns,quant_public.research_schedules,quant_public.research_model_calls FROM PUBLIC;
