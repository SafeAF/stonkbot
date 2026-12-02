-- SQL clocks must have exact nonnull integer JSON types. In particular an
-- array containing JSON null cannot bypass a future-decision guard through
-- three-valued SQL comparisons. The application validates the full AST/model.
CREATE FUNCTION quant.valid_prospective_shape(d jsonb) RETURNS boolean
LANGUAGE plpgsql IMMUTABLE SET search_path=pg_catalog AS $$
DECLARE p jsonb; v jsonb; last_slot bigint; slot bigint; registered bigint; expiry bigint;
BEGIN
 p:=d->'paper';
 IF jsonb_typeof(p) IS DISTINCT FROM 'object' OR p->>'schema' IS DISTINCT FROM 'internal-paper-plan/1'
  OR jsonb_typeof(p->'registered_at') IS DISTINCT FROM 'number'
  OR jsonb_typeof(p->'expires_at') IS DISTINCT FROM 'number'
  OR jsonb_typeof(p->'maximum_look_delay_seconds') IS DISTINCT FROM 'number'
  OR jsonb_typeof(p->'decisions') IS DISTINCT FROM 'array'
  OR jsonb_typeof(d->'maximum_processing_seconds') IS DISTINCT FROM 'number'
 THEN RETURN false; END IF;
 IF (p->>'registered_at')!~'^[0-9]+$' OR (p->>'expires_at')!~'^[0-9]+$'
  OR (p->>'maximum_look_delay_seconds')!~'^[0-9]+$' OR (d->>'maximum_processing_seconds')!~'^[0-9]+$'
 THEN RETURN false; END IF;
 registered:=(p->>'registered_at')::bigint; expiry:=(p->>'expires_at')::bigint;
 IF expiry<=registered OR expiry-registered>31622400 OR jsonb_array_length(p->'decisions') NOT BETWEEN 1 AND 100
  OR (p->>'maximum_look_delay_seconds')::bigint NOT BETWEEN 0 AND 300
  OR (d->>'maximum_processing_seconds')::bigint NOT BETWEEN 1 AND 30
 THEN RETURN false; END IF;
 last_slot:=registered;
 FOR v IN SELECT value FROM jsonb_array_elements(p->'decisions') LOOP
  IF jsonb_typeof(v) IS DISTINCT FROM 'number' OR v::text!~'^[0-9]+$' THEN RETURN false; END IF;
  slot:=(v::text)::bigint;
  IF slot<=last_slot OR slot>=expiry THEN RETURN false; END IF;
  last_slot:=slot;
 END LOOP;
 RETURN true;
EXCEPTION WHEN numeric_value_out_of_range OR invalid_text_representation THEN RETURN false;
END$$;
REVOKE ALL ON FUNCTION quant.valid_prospective_shape(jsonb) FROM PUBLIC;
ALTER TABLE quant.prospective_plans ADD CONSTRAINT prospective_exact_clock_shape CHECK(quant.valid_prospective_shape(definition));
ALTER TABLE quant.prospective_ticks ADD CONSTRAINT prospective_exact_tick_shape CHECK(
 jsonb_typeof(tick->'at_ns') IS NOT DISTINCT FROM 'number' AND (tick->>'at_ns')~'^[0-9]+$'
 AND jsonb_typeof(tick->'observation_prefix_len') IS NOT DISTINCT FROM 'number' AND (tick->>'observation_prefix_len')~'^[0-9]+$'
 AND jsonb_typeof(tick->'portfolio_version') IS NOT DISTINCT FROM 'number' AND (tick->>'portfolio_version')~'^[0-9]+$'
 AND jsonb_typeof(tick->'ordinal') IS NOT DISTINCT FROM 'number' AND (tick->>'ordinal')~'^[0-9]+$'
);
