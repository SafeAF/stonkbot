#!/usr/bin/env python3
"""Actual SQL attack checks in dedicated disposable test DB; no external I/O."""
import json
import hashlib
import os
from pathlib import Path
import subprocess
import uuid
import time
from urllib.parse import urlsplit,urlunsplit
url=os.environ['KERRCO_TEST_DATABASE_URL'];parts=urlsplit(url)
assert parts.path=='/kerrco_quant_test'
nonce=uuid.uuid4().hex
checks=0
def query(role,statement,allowed=True):
    global checks
    target=urlunsplit(parts._replace(netloc=role+'@localhost'))
    result=subprocess.run(['psql',target,'-XAt','-v','ON_ERROR_STOP=1','-c',statement],capture_output=True,text=True)
    assert (result.returncode==0)==allowed,(role,statement,result.stdout,result.stderr)
    checks+=1
    return result.stdout.strip()
for role in ['kerrco_broker','kerrco_model','kerrco_source']:
    assert query(role,'SELECT current_user')==role
    for forbidden in ['SET ROLE kerrco_admin','SET ROLE kerrco_validation_operator','SELECT * FROM quant_validation_private.partitions','CREATE TABLE quant.attack(id int)']:
        query(role,forbidden,False)
query('kerrco_model','SELECT * FROM quant.sources',False)
query('kerrco_model','SELECT * FROM quant.hypotheses',False)
query('kerrco_model','SELECT definition,report FROM quant.research_campaigns',False)
query('kerrco_model','SELECT id,state FROM quant.research_campaigns',True)
query('kerrco_source','SELECT * FROM quant.execution_heads',False)
for role in ['kerrco_research','kerrco_model','kerrco_source','kerrco_broker']:
    query(role,"SELECT quant.reserve_market_stream('"+'a'*64+"','"+'b'*64+"')",False)
    query(role,"INSERT INTO quant.market_stream_endings(attempt_id,receipt)VALUES('"+'a'*64+"','{}')",False)
for role in ['kerrco_model','kerrco_source','kerrco_broker']:
    query(role,'SELECT * FROM quant.market_stream_frames',False)
assert query('kerrco_ingest','SELECT current_user')=='kerrco_ingest'
query('kerrco_research','SELECT * FROM quant.execution_authority_keys',False)
query('kerrco_research',"INSERT INTO quant.research_model_calls(id,task_id,definition,reservation_ids,reserved_microusd)VALUES('"+'a'*64+"','"+'b'*64+"','{}','[]',0)",False)
account='model:permission-fixture:'+nonce
reservation='permission-fixture:'+nonce
query('kerrco_admin',f"INSERT INTO quant.budget_accounts(id,limit_microusd)VALUES('{account}',100)")
query('kerrco_model',f"BEGIN;UPDATE quant.budget_accounts SET reserved_microusd=80 WHERE id='{account}';INSERT INTO quant.budget_reservations(id,budget_id,amount_microusd,state)VALUES('{reservation}','{account}',80,'unknown');COMMIT")
query('kerrco_model',f"INSERT INTO quant.budget_accounts(id,limit_microusd)VALUES('model:attack-{nonce}',100000)",False)
assert query('kerrco_research',f"SELECT count(*)FROM quant.budget_accounts WHERE id='{account}'")=='0'
assert query('kerrco_research',f"SELECT count(*)FROM quant.budget_reservations WHERE id='{reservation}'")=='0'
query('kerrco_research',f"INSERT INTO quant.budget_reservations(id,budget_id,amount_microusd)VALUES('attack-{nonce}','{account}',0)",False)
query('kerrco_model',f"UPDATE quant.budget_accounts SET reserved_microusd=0 WHERE id='{account}'",False)
query('kerrco_model',f"UPDATE quant.budget_reservations SET state='settled',actual_microusd=0 WHERE id='{reservation}'",False)
query('kerrco_model',f"DELETE FROM quant.budget_reservations WHERE id='{reservation}'",False)
query('kerrco_model',f"UPDATE quant.budget_accounts SET limit_microusd=100000 WHERE id='{account}'",False)
# A valid atomic settlement remains possible; then spent consumption cannot rewind.
account2='model:permission-settle:'+nonce;reservation2='permission-settle:'+nonce
query('kerrco_admin',f"INSERT INTO quant.budget_accounts(id,limit_microusd)VALUES('{account2}',100)")
query('kerrco_model',f"BEGIN;UPDATE quant.budget_accounts SET reserved_microusd=80 WHERE id='{account2}';INSERT INTO quant.budget_reservations(id,budget_id,amount_microusd)VALUES('{reservation2}','{account2}',80);COMMIT;BEGIN;UPDATE quant.budget_reservations SET state='settled',actual_microusd=30 WHERE id='{reservation2}';UPDATE quant.budget_accounts SET reserved_microusd=0,spent_microusd=30 WHERE id='{account2}';COMMIT")
query('kerrco_model',f"UPDATE quant.budget_accounts SET spent_microusd=0 WHERE id='{account2}'",False)
# A research author cannot make its own content model-readable by relabeling it.
for suffix,ai,expiry in [('allowed',True,None),('disabled',False,None),('expired',True,1)]:
    record=json.loads((Path(__file__).parent/'fixtures/source.json').read_text())
    record['content']+=' '+nonce+' '+suffix
    record['license']['ai_use_permitted']=ai
    record['license']['expires_at']=expiry
    raw=json.dumps(record,sort_keys=True,separators=(',',':')).encode()
    source=hashlib.sha256(b'research-source/1\0'+raw).hexdigest()
    body=raw.decode().replace("'","''")
    query('kerrco_research',f"INSERT INTO quant.sources(id,record)VALUES('{source}','{body}')")
    assert query('kerrco_model',f"SELECT count(*)FROM quant_public.ai_sources WHERE id='{source}'")=='0'
    at=int(time.time());approval=hashlib.sha256(('approval-'+source).encode()).hexdigest()
    record_digest=hashlib.sha256(raw).hexdigest()
    statement=f"SELECT quant.approve_ai_source('{approval}','{source}','{body}','{record_digest}','"+'e'*64+f"',{at},{at+3600},'synthetic SQL permission test only')"
    query('kerrco_research',statement,False)
    query('kerrco_model',statement,False)
    query('kerrco_validation_operator',statement,ai and expiry is None)
    expected=1 if ai and expiry is None else 0
    assert query('kerrco_model',f"SELECT count(*)FROM quant_public.ai_sources WHERE id='{source}'")==str(expected)
    if expected:
        query('kerrco_model',f"SELECT quant.model_source('{source}',{at+60})")
        revocation=hashlib.sha256(('revocation-'+source).encode()).hexdigest()
        query('kerrco_validation_operator',f"SELECT quant.revoke_ai_source('{revocation}','{approval}','"+'f'*64+"','synthetic revocation probe')")
        assert query('kerrco_model',f"SELECT count(*)FROM quant_public.ai_sources WHERE id='{source}'")=='0'
        query('kerrco_model',f"SELECT quant.model_source('{source}',{at+60})",False)
        query('kerrco_validation_operator',statement,False)
# A broker portfolio is private before attachment and cannot spoof its creator.
unlinked=uuid.uuid4().hex*2
query('kerrco_broker',f"INSERT INTO quant.portfolio_definitions(id,definition,actor)VALUES('{unlinked}','{{\"synthetic_permission_probe\":true}}','kerrco_research')")
assert query('kerrco_broker',f"SELECT actor FROM quant.portfolio_definitions WHERE id='{unlinked}'")=='kerrco_broker'
assert query('kerrco_research',f"SELECT count(*)FROM quant.portfolio_definitions WHERE id='{unlinked}'")=='0'
# A deliberately synthetic SQL row tests the boundary, not a valid trading lane.
portfolio=uuid.uuid4().hex*2;lane=uuid.uuid4().hex*2
query('kerrco_admin',f"INSERT INTO quant.portfolio_definitions(id,definition)VALUES('{portfolio}','{{\"synthetic_permission_probe\":true}}');INSERT INTO quant.execution_definitions(id,account_id,portfolio_id,definition,initial_portfolio_version,initial_portfolio_hash)VALUES('{lane}','synthetic-sql-{nonce}','{portfolio}','{{\"synthetic_permission_probe\":true}}',0,'"+'a'*64+"')")
assert query('kerrco_research',f"SELECT count(*)FROM quant.portfolio_definitions WHERE id='{portfolio}'")=='0'
assert query('kerrco_broker',f"SELECT count(*)FROM quant.portfolio_definitions WHERE id='{portfolio}'")=='1'
assert query('kerrco_validation_operator',f"SELECT count(*)FROM quant.portfolio_definitions WHERE id='{portfolio}'")=='1'
query('kerrco_validation_operator',f"UPDATE quant.portfolio_heads SET snapshot_hash=snapshot_hash WHERE portfolio_id='{portfolio}'",False)
query('kerrco_validation_operator',"INSERT INTO quant.portfolio_events(portfolio_id,version)VALUES(NULL,0)",False)
query('kerrco_research',f"INSERT INTO quant.portfolio_heads(portfolio_id,version,snapshot_hash,snapshot)VALUES('{portfolio}',0,'"+'b'*64+"','{\"environment\":\"internal_paper\",\"qualified\":false,\"live_eligible\":false}')",False)
print(json.dumps({'schema':'program-permission-probes/1','actual_connections':checks,'passed':True,'synthetic_only':True,'provider_requests':0,'orders':0}))
