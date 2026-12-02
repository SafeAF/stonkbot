-- Keep immutable evidence intact while preventing huge single tokens from
-- monopolizing the PostgreSQL text parser during indexing or ordinary search.
-- This helper is pure and confers no authority or data access.
CREATE FUNCTION quant.bounded_research_document(p_text text)RETURNS tsvector
LANGUAGE sql IMMUTABLE PARALLEL SAFE SET search_path=pg_catalog AS $$
 SELECT to_tsvector('simple',left(p_text,8192))
$$;
DROP INDEX quant.hypothesis_search;
DROP INDEX quant.source_search;
DROP INDEX quant.finding_search;
DROP INDEX quant.research_campaign_search;
CREATE INDEX hypothesis_search ON quant.hypotheses USING gin(quant.bounded_research_document(mechanism||' '||evidence::text));
CREATE INDEX source_search ON quant.sources USING gin(quant.bounded_research_document(record::text));
CREATE INDEX finding_search ON quant.findings USING gin(quant.bounded_research_document(record::text));
CREATE INDEX research_campaign_search ON quant.research_campaigns USING gin(quant.bounded_research_document(definition::text));
CREATE OR REPLACE VIEW quant_public.knowledge WITH(security_barrier=true)AS
 SELECT id,'hypothesis'AS kind,evidence AS record,
 quant.bounded_research_document(mechanism||' '||evidence::text)AS document,
 length(mechanism||' '||evidence::text)>8192 AS search_truncated FROM quant.hypotheses
 UNION ALL SELECT id,'source',record,quant.bounded_research_document(record::text),length(record::text)>8192 FROM quant.sources
 UNION ALL SELECT id,'finding',record,quant.bounded_research_document(record::text),length(record::text)>8192 FROM quant.findings;
-- NOT VALID preserves existing rows exactly; every new row is checked. The
-- wider byte cap accommodates the escaping of bounded typed source content.
ALTER TABLE quant.sources ADD CONSTRAINT source_record_byte_bound CHECK(octet_length(record::text)<=4194304)NOT VALID;
ALTER TABLE quant.findings ADD CONSTRAINT finding_record_byte_bound CHECK(octet_length(record::text)<=4194304)NOT VALID;
ALTER TABLE quant.hypotheses ADD CONSTRAINT hypothesis_record_byte_bound CHECK(octet_length(evidence::text)<=4194304 AND octet_length(mechanism)<=65536)NOT VALID;
ALTER TABLE quant.research_campaigns ADD CONSTRAINT campaign_record_byte_bound CHECK(octet_length(definition::text)<=4194304)NOT VALID;
