ALTER TABLE quant.attempts ADD COLUMN job_id text;
ALTER TABLE quant.attempts ADD COLUMN job_fence bigint;
ALTER TABLE quant.attempts ADD CONSTRAINT attempt_job_pair CHECK((job_id IS NULL)=(job_fence IS NULL));
ALTER TABLE quant.attempts ADD CONSTRAINT attempt_job_lease FOREIGN KEY(job_id,job_fence) REFERENCES quant.job_attempts(job_id,fence);
CREATE UNIQUE INDEX one_attempt_per_job_lease ON quant.attempts(job_id,job_fence) WHERE job_id IS NOT NULL;
CREATE OR REPLACE FUNCTION quant.protect_attempt() RETURNS trigger LANGUAGE plpgsql AS $$ BEGIN IF TG_OP='DELETE' OR OLD.state<>'running' OR ROW(NEW.id,NEW.experiment_id,NEW.started_at,NEW.job_id,NEW.job_fence) IS DISTINCT FROM ROW(OLD.id,OLD.experiment_id,OLD.started_at,OLD.job_id,OLD.job_fence) THEN RAISE EXCEPTION 'attempt history cannot change'; END IF; RETURN NEW; END $$;
