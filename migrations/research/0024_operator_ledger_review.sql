-- Independent authority review can read a broker-linked ledger consistently;
-- it cannot append financial events, alter heads or operate the broker.
CREATE OR REPLACE FUNCTION quant.execution_portfolio_access(p_id text)RETURNS boolean LANGUAGE sql VOLATILE SECURITY DEFINER SET search_path=pg_catalog,quant AS $$
 SELECT session_user IN('kerrco_admin','kerrco_broker')
 OR(session_user='kerrco_validation_operator'AND EXISTS(SELECT 1 FROM quant.execution_definitions WHERE portfolio_id=p_id))
 OR(session_user='kerrco_research'
 AND NOT EXISTS(SELECT 1 FROM quant.execution_definitions WHERE portfolio_id=p_id)
 AND NOT EXISTS(SELECT 1 FROM quant.portfolio_definitions WHERE id=p_id AND actor='kerrco_broker'))
$$;
