CREATE TABLE quant.acquisitions (
  id text PRIMARY KEY CHECK(id ~ '^[0-9a-f]{64}$'),
  request jsonb NOT NULL,
  state text NOT NULL CHECK(state IN ('registered','running','failed','completed')) DEFAULT 'registered',
  cursor jsonb NOT NULL,
  requests_used integer NOT NULL DEFAULT 0 CHECK(requests_used >= 0),
  bytes_received bigint NOT NULL DEFAULT 0 CHECK(bytes_received >= 0),
  lease_owner text,
  lease_until timestamptz,
  fence bigint NOT NULL DEFAULT 0,
  output_hash text CHECK(output_hash IS NULL OR output_hash ~ '^[0-9a-f]{64}$'),
  failure text,
  created_at timestamptz NOT NULL DEFAULT clock_timestamp(),
  updated_at timestamptz NOT NULL DEFAULT clock_timestamp()
);
CREATE TABLE quant.acquisition_pages (
  acquisition_id text NOT NULL REFERENCES quant.acquisitions(id),
  request_ordinal integer NOT NULL CHECK(request_ordinal > 0),
  cursor_in jsonb NOT NULL,
  cursor_out jsonb,
  raw_hash text NOT NULL CHECK(raw_hash ~ '^[0-9a-f]{64}$'),
  status integer NOT NULL CHECK(status BETWEEN 100 AND 599),
  bytes bigint NOT NULL CHECK(bytes >= 0),
  received_at bigint NOT NULL CHECK(received_at >= 0),
  accepted boolean NOT NULL,
  PRIMARY KEY(acquisition_id,request_ordinal)
);
CREATE FUNCTION quant.protect_acquisition_definition() RETURNS trigger LANGUAGE plpgsql AS $$
BEGIN
  IF TG_OP = 'DELETE' OR NEW.id IS DISTINCT FROM OLD.id OR NEW.request IS DISTINCT FROM OLD.request
    OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
    RAISE EXCEPTION 'acquisition definition is immutable';
  END IF;
  IF OLD.state = 'completed' AND NEW IS DISTINCT FROM OLD THEN
    RAISE EXCEPTION 'completed acquisition is immutable';
  END IF;
  RETURN NEW;
END
$$;
CREATE TRIGGER protect_acquisition_definition BEFORE UPDATE OR DELETE ON quant.acquisitions
  FOR EACH ROW EXECUTE FUNCTION quant.protect_acquisition_definition();
CREATE TRIGGER immutable_acquisition_page BEFORE UPDATE OR DELETE ON quant.acquisition_pages
  FOR EACH ROW EXECUTE FUNCTION quant.reject_mutation();
REVOKE ALL ON quant.acquisitions,quant.acquisition_pages FROM PUBLIC;
REVOKE ALL ON FUNCTION quant.protect_acquisition_definition() FROM PUBLIC;
