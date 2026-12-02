#!/usr/bin/env python3
"""Actual PostgreSQL long-token/resource regression; synthetic records only."""
import hashlib
import json
import os
from pathlib import Path
import subprocess
import time
import uuid
from urllib.parse import urlsplit,urlunsplit

root=Path(__file__).resolve().parents[1]
parts=urlsplit(os.environ['KERRCO_TEST_DATABASE_URL'])
assert parts.path=='/kerrco_quant_test'
url=urlunsplit(parts._replace(netloc='kerrco_research@localhost'))
nonce=uuid.uuid4().hex
identity=hashlib.sha256(nonce.encode()).hexdigest()
needle='boundedneedle'+nonce
checks=0
def query(statement,denied=None):
    global checks
    result=subprocess.run(['psql',url,'-XAtq','-v','ON_ERROR_STOP=1','-c',statement],text=True,capture_output=True,timeout=12)
    if denied:
        assert result.returncode!=0 and denied in result.stderr,'expected record byte constraint did not reject'
    else:assert result.returncode==0,'bounded knowledge SQL failed; synthetic diagnostics retained in test output'
    checks+=1
    return result.stdout.strip()
start=time.monotonic()
query("BEGIN;SET LOCAL statement_timeout='5s';INSERT INTO quant.findings(id,record)VALUES('"+identity+"',jsonb_build_object('schema','synthetic-resource-probe/1','content','"+needle+" '||repeat('x',1800000)||' suffixneverindexed'));COMMIT;")
assert time.monotonic()-start<10
observed=json.loads(query("SELECT json_build_object('bytes',octet_length(record->>'content'),'sha256',encode(sha256(convert_to(record->>'content','UTF8')),'hex'),'truncated',search_truncated,'prefix',document@@plainto_tsquery('simple','"+needle+"'),'suffix',document@@plainto_tsquery('simple','suffixneverindexed'))FROM quant_public.knowledge WHERE id='"+identity+"'"))
expected=needle+' '+'x'*1800000+' suffixneverindexed'
assert observed=={'bytes':len(expected),'sha256':hashlib.sha256(expected.encode()).hexdigest(),'truncated':True,'prefix':True,'suffix':False}
assert query("SELECT count(*)FROM pg_indexes WHERE schemaname='quant'AND indexname IN('hypothesis_search','source_search','finding_search','research_campaign_search')AND indexdef LIKE '%bounded_research_document%'")=='4'
for suffix,table,column in [('source','sources','record'),('finding','findings','record')]:
    row=hashlib.sha256((nonce+suffix).encode()).hexdigest()
    query("BEGIN;SET LOCAL statement_timeout='5s';INSERT INTO quant."+table+"(id,"+column+")VALUES('"+row+"',jsonb_build_object('content',repeat('x',4194304)));COMMIT;",suffix+'_record_byte_bound')
query("INSERT INTO quant.hypotheses(id,mechanism,evidence)VALUES('"+nonce+"',repeat('x',65537),'{}')",'hypothesis_record_byte_bound')
campaign=hashlib.sha256((nonce+'campaign').encode()).hexdigest()
query("BEGIN;SET LOCAL statement_timeout='5s';INSERT INTO quant.research_campaigns(id,structural_id,definition,experiment_ids,trial_slots_reserved,job_attempt_slots_reserved)VALUES('"+campaign+"','"+campaign+"',jsonb_build_object('content',repeat('x',4194304)),'[\""+identity+"\"]',1,3);COMMIT;",'campaign_record_byte_bound')
query("UPDATE quant.findings SET record='{}'WHERE id='"+identity+"'",'permission denied')
state=root/'.runtime/test/knowledge-bounds'/nonce
result=subprocess.run([str(root/'target/debug/kerrco'),'--state-dir',str(state),'--database-url',url,'search',needle],text=True,capture_output=True,timeout=20)
assert result.returncode==0,'native bounded knowledge query failed'
records=json.loads(result.stdout);record=next(r for r in records if r['id']==identity)
assert record['search_truncated']is True and record['record_truncated']is True
assert record['record']['retained_record_id']==identity and len(record['record']['preview'])<=8192
assert len(result.stdout.encode())<100000
assert json.loads(query("SELECT json_build_object('bytes',octet_length(record->>'content'),'sha256',encode(sha256(convert_to(record->>'content','UTF8')),'hex'))FROM quant.findings WHERE id='"+identity+"'"))=={'bytes':len(expected),'sha256':hashlib.sha256(expected.encode()).hexdigest()}
print(json.dumps({'schema':'knowledge-resource-probes/1','sql_connections':checks,'native_queries':1,'bounded_long_token_insert':True,'all_four_indexes_bounded':True,'stored_content_unchanged':True,'explicit_search_and_display_truncation':True,'oversized_inserts_denied':4,'passed':True,'provider_requests':0}))
