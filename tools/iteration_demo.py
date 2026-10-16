"""Independent iteration, native execution, cleanup and editor consumers."""
import json
from pathlib import Path
import subprocess
from build_native import build
from demo_support import ROOT,ARTIFACT_ROOT,binary
from editor_demo import frame,read_frames,position,offset,request,notify

OUT=ARTIFACT_ROOT/'iteration-demo';OUT.mkdir(parents=True,exist_ok=True)
FILES=OUT/'files';FILES.mkdir(exist_ok=True)
def save(name,value):
    path=OUT/(name+'.json');path.parent.mkdir(parents=True,exist_ok=True)
    path.write_text(json.dumps(value,ensure_ascii=False,indent=2)+'\n',encoding='utf-8');return value
def call(name,command,status=0):
    result=subprocess.run([*map(str,command),'--json'],capture_output=True,timeout=60)
    assert result.returncode==status and not result.stderr,(name,result.returncode,result.stdout[:1500],result.stderr[:1000])
    return save(name,json.loads(result.stdout))
def cli(name,*args,status=0):return call(name,[binary(),*args],status)
def comparable(value):
    value=json.loads(json.dumps(value));value.pop('vm',None);value.pop('native',None)
    if 'metrics' in value:value['metrics'].pop('elapsed_ns')
    return value
engines={'ast':[],'vm':['--ir-vm'],'reference':['--ir-reference']}
def source(label,text):
    entry=FILES/(label+'.origin');entry.write_bytes(('// 🧪 বাংলা\r\n'+text).encode('utf-8'));return entry
def triple(label,entry,status=0):
    reports=[cli(label+'-'+name,'project-run',entry,*flags,'--metrics',status=status) for name,flags in engines.items()]
    assert all(comparable(r)==comparable(reports[0]) for r in reports),label
    return reports[0]
receipts=[]
def native(label,entry):
    out=ARTIFACT_ROOT/'iteration-builds'/label;receipt=build(entry,out,binary());receipts.append(receipt)
    save(label+'-native-source',json.loads((out/'emission.json').read_bytes()));return Path(receipt['executable'])

for i in range(32):
    size=i%17;cutoff=i%13;bias=i%7
    text=f'var input=range(0,{size});var sum=0;for item in input{{input=[-1];if item%3==0{{continue;}}if item>={cutoff}{{break;}}sum=sum+item+{bias};}}print(sum);'
    expected=sum(v+bias for v in range(size) if v%3 and v<cutoff)
    assert triple(f'oracle-{i:02d}',source(f'oracle-{i:02d}',text))['output']==[str(expected)]

focused=[
 ('snapshot','record Row{n:Int}var rows=[Row(n:1),Row(n:2)];var total=0;for row in rows{rows[1].n=99;total=total+row.n;}print(total);print(rows[1].n);',0),
 ('captures','fn factory<T>(items:List<T>,fallback:T)->Fn()->T{for item in items{return fn [item]()->T{return item;};}return fn [fallback]()->T{return fallback;};}let f=factory([7],0);let empty:List<Text>=[];let g=factory(empty,"fallback");print(f());print(g());var callbacks:List<Fn()->Int>=[];for item in [1,2,3]{let op=fn [item]()->Int{return item;};callbacks=callbacks+[op];}for operation in callbacks{print(operation());}',0),
 ('unicode','var text="Aবাংলা🧪é\\\"\\\\\\n";for ch in text{text="changed";print(ch);}print(text);',0),
 ('control','fn choose()->Int{for a in [1,2]{for b in [1,2,3]{if b==1{continue;}if a==1{break;}return a+b;}}return 0;}print(choose());',0),
 ('fuel','for item in range(0,20000){}',1),
 ('depth','fn walk(n:Int)->Int{for item in [n]{return walk(item+1);}return 0;}print(walk(0));',1),
 ('callbacks','fn quiet()->Unit{}fn noisy()->Unit{print(7);}for callback in [fn quiet,fn noisy]{callback();}',0),
 ('propagation','import "std:result" as r;fn check(n:Int)->r.Result<Int,Text>{if n<0{return r.err("negative");}return r.ok(n);}fn sum(items:List<Int>)->r.Result<Int,Text>{var total=0;for item in items{let value=check(item)?;total=total+value;}return r.ok(total);}print(sum([1,2]));print(sum([1,-1,2]));',0),
]
for label,text,status in focused:
    entry=source(label,text)
    # Checking first prevents expensive native builds for malformed client data.
    cli(label+'-check','project-check',entry)
    expected=triple(label,entry,status);exe=native(label,entry);actual=call(label+'-native',[exe,'--metrics'],status)
    assert comparable(expected)==comparable(actual),label

# Typed loop bindings, postorder IR and checked edits have actual consumers.
entry=FILES/'captures.origin';inspection=cli('inspection','project-inspect',entry);ir=cli('ir','project-ir',entry);syntax=cli('ast','ast',entry)
module=next(m for m in inspection['modules'] if m['path']=='captures.origin')
loop=next(s for s in module['semantic']['symbols'] if s['kind']=='loop_binding' and s['name']=='item')
assert loop['mutable'] is False
assert any(n['operation']['kind']=='for' for n in ir['nodes']) and any(s['kind']=='iteration' for f in ir['functions'] for s in f['slots'])
sources={m['path']:m['source'] for m in inspection['modules']}
req=save('request',{'schema_version':'origin.project-rename/0.15','expected_sources':sources,'symbol_id':loop['id'],'new_name':'element'})
preview=cli('preview','project-rename',entry,OUT/'request.json')
renamed=OUT/'renamed';renamed.mkdir(exist_ok=True)
for path,text in preview['new_sources'].items():
    if not path.startswith('std:'):(renamed/path).write_bytes(text.encode('utf-8'))
assert cli('renamed','project-run',renamed/'captures.origin')['output']==cli('before-rename','project-run',entry)['output']
for keyword in ['for','in']:
    req['new_name']=keyword;save('reserved-request-'+keyword,req)
    assert cli('reserved-'+keyword,'project-rename',entry,OUT/('reserved-request-'+keyword+'.json'),status=1)['diagnostics'][0]['code']=='E0404'
formatted=cli('format','fmt',entry);formatted_entry=source('formatted',formatted['formatted_source'])
assert cli('formatted','project-run',formatted_entry)['output']==cli('before-format','project-run',entry)['output']
cli('recovery','recover',source('broken','for in [1]{} let good=1;'),status=1)
for label,text,code in [('not-iterable','for item in 3{}','E0297'),('immutable','for item in [1]{item=2;}','E0210'),('escaped','for item in [1]{}print(item);','E0206')]:
    assert cli(label,'project-check',source(label,text),status=1)['diagnostics'][0]['code']==code

# A writer inside iteration must retain the existing primary error/finalizer
# rules on loop transfers, propagated errors and returned errors.
prefix='import "std:fs" as fs;import "std:result" as r;'
write='match fs.write_text(writer,"prefix"){r.Result::Ok{value:n}=>{}r.Result::Err{error:e}=>{assert(false);}}'
root_script='match fs.create_root(){r.Result::Ok{value:root}=>{BODY}r.Result::Err{error:e}=>{assert(false);}}'
for label,exit,status in [('trap','assert(false);',1),('break','break;',1),('continue','continue;',1),('returned','return r.err("stop");',0),('propagated','let value=fail()?;',0)]:
    body='for item in [1]{using writer=fs.open_write_new(root,"out.txt"){'+write+exit+'}else failure{assert(false);}}'
    if label in ['returned','propagated']:
        funcs='fn fail()->r.Result<Int,Text>{return r.err("stop");}fn process(root:fs.CreateDir)->r.Result<Int,Text>{'+body+'return r.ok(0);}'
        text=prefix+funcs+root_script.replace('BODY','print(process(root));')
    else:text=prefix+root_script.replace('BODY',body)
    entry=source('io-'+label,text);cli('io-'+label+'-check','project-check',entry);exe=native('io-'+label,entry);values=[]
    for engine in [*engines,'native']:
        folder=OUT/('io-'+label+'-'+engine);folder.mkdir(exist_ok=True);dest=folder/'out.txt';dest.unlink(missing_ok=True)
        command=[exe] if engine=='native' else [binary(),'project-run',entry,*engines[engine]]
        report=call('io-'+label+'-'+engine,[*command,'--metrics','--explicit-io','--allow-create',folder],status)
        assert dest.read_bytes()==b'prefix' and report['io']['resources']['live_handles']==0
        values.append(comparable(report))
    assert all(v==values[0] for v in values),label

# Unicode unsaved LSP loop identity, capture references, rename and repair.
project=OUT/'editor';project.mkdir(exist_ok=True);original='for item in [1,2]{let f=fn [item]()->Int{return item;};print(f());}'
disk=project/'main.origin';disk.write_text(original,encoding='utf-8');text='// unsaved বাংলা 🧪\r\n'+original;uri=disk.as_uri();query={'textDocument':{'uri':uri},'position':position(text,text.index('[item]')+1)}
messages=[request(1,'initialize',{'rootUri':project.as_uri(),'initializationOptions':{'entry':'main.origin'},'capabilities':{'workspace':{'workspaceEdit':{'documentChanges':True}}}}),notify('initialized',{}),notify('textDocument/didOpen',{'textDocument':{'uri':uri,'languageId':'origin','version':2,'text':text}}),request(2,'textDocument/definition',query),request(3,'textDocument/hover',query),request(4,'textDocument/rename',{**query,'newName':'element'}),request(5,'origin/effects',{}),notify('textDocument/didChange',{'textDocument':{'uri':uri,'version':3},'contentChanges':[{'text':text.replace('[1,2]','true',1)}]}),request(6,'origin/effects',{}),notify('textDocument/didChange',{'textDocument':{'uri':uri,'version':4},'contentChanges':[{'text':text}]}),request(7,'origin/effects',{}),request(8,'shutdown',None),notify('exit',None)]
result=subprocess.run([str(binary('origin-lsp')),'--stdio'],input=b''.join(map(frame,messages)),capture_output=True,timeout=45);assert result.returncode==0 and not result.stderr
replies=read_frames(result.stdout);by_id={r['id']:r for r in replies if 'id' in r};assert all('error' not in by_id[i] for i in [1,2,3,4,5,7,8]);assert 'error' in by_id[6] and by_id[5]['result']==by_id[7]['result']
assert by_id[2]['result']['range']['start']==position(text,text.index('for item')+4)
assert 'Int' in by_id[3]['result']['contents']['value'];changes=by_id[4]['result']['documentChanges'];assert len(changes)==1 and changes[0]['textDocument']['version']==2
changed=text
for edit in sorted(changes[0]['edits'],key=lambda e:offset(text,e['range']['start']),reverse=True):
    a,b=offset(text,edit['range']['start']),offset(text,edit['range']['end']);assert text[a:b]=='item';changed=changed[:a]+edit['newText']+changed[b:]
assert cli('lsp-renamed','project-run',source('lsp-renamed',changed))['output']==['1','2']
assert disk.read_text()==original;save('lsp-effects',by_id[5]['result'])
(OUT/'lsp-transcript.txt').write_text(json.dumps({'client':messages,'server':replies},ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
(OUT/'native-receipts.txt').write_text(json.dumps(receipts,indent=2)+'\n',encoding='utf-8')
print('Iteration: 32 host oracles across three runners, eight compiled native cases, five four-engine physical writer exits, metadata/rename/format/recovery and Unicode LSP repair passed.')
