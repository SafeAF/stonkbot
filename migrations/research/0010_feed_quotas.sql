-- Installation/database-wide provider guard. This is deliberately independent
-- of acquisition identity and credentials; it is not an account-global quota.
CREATE TABLE quant.feed_provider_budgets (
  provider text PRIMARY KEY CHECK(provider IN ('alpaca','massive')),
  daily_limit integer NOT NULL DEFAULT 1000 CHECK(daily_limit BETWEEN 1 AND 1000),
  budget_day date NOT NULL DEFAULT (clock_timestamp() AT TIME ZONE 'UTC')::date,
  requests_used integer NOT NULL DEFAULT 0 CHECK(requests_used BETWEEN 0 AND 1000),
  next_allowed timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
INSERT INTO quant.feed_provider_budgets(provider) VALUES('alpaca'),('massive');
REVOKE ALL ON quant.feed_provider_budgets FROM PUBLIC;

CREATE FUNCTION quant.protect_acquisition_counters() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF NEW.requests_used<OLD.requests_used OR NEW.bytes_received<OLD.bytes_received OR NEW.fence<OLD.fence THEN
    RAISE EXCEPTION 'acquisition counters and fence cannot decrease';
  END IF;
  RETURN NEW;
END
$$;
CREATE TRIGGER protect_acquisition_counters BEFORE UPDATE ON quant.acquisitions
  FOR EACH ROW EXECUTE FUNCTION quant.protect_acquisition_counters();
REVOKE ALL ON FUNCTION quant.protect_acquisition_counters() FROM PUBLIC;

CREATE FUNCTION quant.reserve_feed_request(p_id text,p_owner text,p_fence bigint)
RETURNS TABLE(request_ordinal integer,bytes_received bigint,retry_at bigint)
LANGUAGE plpgsql SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
DECLARE
  a quant.acquisitions%ROWTYPE;
  b quant.feed_provider_budgets%ROWTYPE;
  today date := (clock_timestamp() AT TIME ZONE 'UTC')::date;
  request_cap bigint;
  total_cap bigint;
  page_cap bigint;
  spacing bigint;
  provider_floor bigint;
  used_today integer;
BEGIN
  SELECT * INTO a FROM quant.acquisitions WHERE id=p_id FOR UPDATE;
  IF NOT FOUND OR a.state<>'running' OR a.lease_owner IS DISTINCT FROM p_owner
    OR a.fence<>p_fence OR a.lease_until IS NULL OR a.lease_until<=clock_timestamp() THEN
    RAISE EXCEPTION 'acquisition lease is not authoritative';
  END IF;
  total_cap:=(a.request#>>'{limits,max_total_bytes}')::bigint;
  page_cap:=LEAST((a.request#>>'{limits,max_page_bytes}')::bigint,total_cap);
  IF total_cap IS NULL OR total_cap NOT BETWEEN 1 AND 268435456 OR page_cap IS NULL
    OR page_cap NOT BETWEEN 1 AND 16777216 THEN RAISE EXCEPTION 'invalid feed byte quota';END IF;
  request_cap:=LEAST((a.request#>>'{limits,max_requests}')::bigint,total_cap/page_cap);
  IF request_cap IS NULL OR request_cap NOT BETWEEN 1 AND 1000 OR a.requests_used>=request_cap
    OR a.bytes_received>=total_cap THEN RAISE EXCEPTION 'acquisition request/byte quota exhausted';END IF;
  SELECT * INTO b FROM quant.feed_provider_budgets WHERE provider=a.request->>'provider' FOR UPDATE;
  IF NOT FOUND THEN RAISE EXCEPTION 'unknown provider quota';END IF;
  IF b.budget_day>today THEN RAISE EXCEPTION 'provider budget clock moved backwards';END IF;
  provider_floor:=CASE b.provider WHEN 'alpaca' THEN 300 ELSE 12000 END;
  spacing:=GREATEST((a.request#>>'{limits,minimum_interval_ms}')::bigint,provider_floor);
  IF spacing IS NULL OR spacing NOT BETWEEN provider_floor AND 60000 THEN RAISE EXCEPTION 'invalid provider spacing';END IF;
  used_today:=CASE WHEN b.budget_day=today THEN b.requests_used ELSE 0 END;
  IF b.next_allowed>clock_timestamp() THEN
    RETURN QUERY SELECT NULL::integer,a.bytes_received,ceil(extract(epoch FROM b.next_allowed))::bigint;
    RETURN;
  END IF;
  IF used_today>=b.daily_limit THEN
    RETURN QUERY SELECT NULL::integer,a.bytes_received,
      ceil(extract(epoch FROM ((today+1)::timestamp AT TIME ZONE 'UTC')))::bigint;
    RETURN;
  END IF;
  -- Both reservations are one SQL transaction. A timeout, process death, stale
  -- response or parse failure cannot reclaim a sent request's daily allowance.
  UPDATE quant.feed_provider_budgets SET budget_day=today,requests_used=used_today+1,
    next_allowed=clock_timestamp()+spacing*interval '1 millisecond',updated_at=clock_timestamp()
    WHERE provider=b.provider;
  UPDATE quant.acquisitions SET requests_used=quant.acquisitions.requests_used+1,
    lease_until=clock_timestamp()+interval '180 seconds',updated_at=clock_timestamp()
    WHERE id=p_id AND lease_owner=p_owner AND fence=p_fence AND state='running'
      AND lease_until>clock_timestamp() RETURNING * INTO a;
  IF NOT FOUND THEN RAISE EXCEPTION 'acquisition lease expired during provider reservation';END IF;
  RETURN QUERY SELECT a.requests_used,a.bytes_received,NULL::bigint;
END
$$;
REVOKE ALL ON FUNCTION quant.reserve_feed_request(text,text,bigint) FROM PUBLIC;
