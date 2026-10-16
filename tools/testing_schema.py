"""Strict schema for source-bound ORIGIN test reports (not executable input)."""
import json
from pathlib import Path
def obj(properties,required=None):
    return {'type':'object','required':list(properties) if required is None else required,'additionalProperties':False,'properties':properties}
def integer(maximum=2**64-1):return {'type':'integer','minimum':0,'maximum':maximum}
def ref(name):return {'$ref':'urn:origin:execution:0.17#/$defs/'+name}
def document():
    text={'type':'string'};path={'type':'string','maxLength':1024}
    diagnostic=obj({'path':path,'code':{'type':'string','pattern':'^E[0-9]{4}$'},'message':{'type':'string','maxLength':4096},'message_bytes':integer(),'message_truncated':{'type':'boolean'},'span':obj({'start':integer(),'end':integer()}),'line':{'type':'integer','minimum':1},'column':{'type':'integer','minimum':1},'help':{'type':['string','null'],'maxLength':4096},'help_bytes':integer(),'help_truncated':{'type':'boolean'}})
    runtime={'metrics':ref('metrics'),'vm':ref('vm_stats'),'io':ref('io_report')}
    passed=obj({'kind':{'const':'passed'},'output':{'type':'array','maxItems':10000,'items':text},**runtime},['kind','output','io'])
    compile_failure=obj({'kind':{'const':'failed'},'phase':{'enum':['compile','lower']},'diagnostic':diagnostic})
    runtime_failure=obj({'kind':{'const':'failed'},'phase':{'const':'runtime'},'diagnostic':diagnostic,**runtime},['kind','phase','diagnostic','io'])
    skipped=obj({'kind':{'const':'skipped'},'reason':{'enum':['fail_fast','trace_capacity']}})
    limits=obj({key:integer(value) for key,value in {'entries':4096,'tests':128,'sources':512,'source_bytes':16*1048576,'trace_bytes':32*1048576}.items()})
    result=obj({'schema_version':{'const':'origin.tests/0.2'},'compiler_version':{'type':'string','pattern':r'^[0-9]+\.[0-9]+\.[0-9]+$'},'engine':{'enum':['ast','ir_vm','ir_reference']},'fail_fast':{'type':'boolean'},'status':{'enum':['passed','failed','stopped']},'limits':limits,'usage':obj({'discovery_entries':integer(4096),'source_bytes':integer(16*1048576),'trace_bytes':integer(32*1048576)}),'summary':obj({key:integer(128) for key in ['total','passed','failed','skipped']}),'sources':{'type':'object','maxProperties':512,'additionalProperties':{'type':'string','maxLength':1048576}},'input_errors':{'type':'object','maxProperties':512,'additionalProperties':{'type':'string','maxLength':4096}},'cases':{'type':'array','minItems':1,'maxItems':128,'items':obj({'entry':path,'outcome':{'oneOf':[passed,compile_failure,runtime_failure,skipped]}})}})
    return {'$schema':'https://json-schema.org/draft/2020-12/schema','$id':'urn:origin:tests:0.2',**result}
if __name__=='__main__':
    root=Path(__file__).resolve().parents[1]
    (root/'docs/schemas/tests.schema.json').write_text(json.dumps(document(),indent=2)+'\n',encoding='utf-8',newline='\n')
