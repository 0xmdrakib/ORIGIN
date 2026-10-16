"""Actual native builds: independent result/metering/IO oracles and timings."""
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
from build_native import build
from demo_support import ROOT,ARTIFACT_ROOT,binary

OUT=ARTIFACT_ROOT/'native-demo';OUT.mkdir(parents=True,exist_ok=True)
FILES=OUT/'files';FILES.mkdir(exist_ok=True)
BUILDS=ARTIFACT_ROOT/'native-builds'
def save(name,value):
    path=OUT/(name+'.json');path.parent.mkdir(parents=True,exist_ok=True)
    path.write_text(json.dumps(value,ensure_ascii=False,indent=2)+'\n',encoding='utf-8');return value
def run(name,command,status=None):
    result=subprocess.run([*map(str,command),'--json'],capture_output=True,timeout=45)
    assert result.returncode in [0,1] and not result.stderr,(name,result.returncode,result.stderr[:2000])
    if status is not None:assert result.returncode==status,(name,result.stdout[:1000])
    return result.returncode,save(name,json.loads(result.stdout))
def comparable(value):
    value=json.loads(json.dumps(value));value.pop('native',None);value.pop('vm',None)
    if 'metrics' in value:value['metrics'].pop('elapsed_ns')
    return value
receipts=[]
def native(entry,label,release=False,compiler=None):
    receipt=build(entry,BUILDS/label,compiler or binary(),release)
    receipts.append(receipt)
    save(label+'-source',json.loads((BUILDS/label/'emission.json').read_bytes()))
    return Path(receipt['executable'])
def pair(entry,label):
    code,expected=run(label+'-ast',[binary(),'project-run',entry,'--metrics'])
    exe=native(entry,label)
    _,actual=run(label+'-native',[exe,'--metrics'],code)
    assert comparable(expected)==comparable(actual),(label,expected,actual)
    assert 0<=actual['native']['peak_slots']<=actual['native']['live_slot_limit']==65536
    return exe

cases=[
 'fn id<T>(v:T)->T{return v;}fn make<T>(v:T)->Fn()->T{return fn [v]()->T{return v;};}let f:Fn(Int)->Int=fn id;let c=make(9);print(f(c()));',
 'record R{xs:List<List<Int>>}var v=R(xs:[[1,2],[3,4]]);v.xs[1][0]=8;let copied=v;v.xs[0]=[6];print(copied);print(v);print(len(v.xs));',
 'fn zero()->Int{print("left");return 99;}var a=[[1]];a[1][zero()]=zero();',
 'print(false&&1/0==0);print(true||1/0==0);print(!false);print(-5);print(7%3);',
 'print(9223372036854775807+1);',
 'print(4/0);',
 'print(4%0);',
 'fn recurse(n:Int)->Int{return recurse(n+1);}print(recurse(0));',
 'var n=0;while true{n=n+1;if n==3{continue;}if n==5{break;}print(n);}print(n);',
 'while true{}',
 '// Rust injection: "};fn injected(){}//\nprint("বাংলা 🧪 \\\" \\\\ \\n");',
 'import "std:list" as list;let bias=7;let map=fn [bias](n:Int)->Int{return n+bias;};let keep=fn [](n:Int)->Bool{return n%2==0;};let sum=fn [](a:Int,b:Int)->Int{return a+b;};print(list.fold(list.filter(list.map(range(0,12),map),keep),0,sum));',
]
# Check focused source syntax/types before the more expensive native corpus.
for i,source in enumerate(cases):
    entry=FILES/f'case-{i:02d}.origin';entry.write_bytes(('// Unicode 🧪 বাংলা\r\n'+source).encode('utf-8'))
    check=subprocess.run([str(binary()),'project-check',str(entry),'--json'],capture_output=True,timeout=45)
    assert check.returncode==0 and not check.stderr,(i,check.stdout,check.stderr)

admitted=0
for entry in sorted((ROOT/'examples').rglob('*.origin')):
    check=subprocess.run([str(binary()),'project-check',str(entry),'--json'],capture_output=True,timeout=45)
    if check.returncode==0:
        pair(entry,f'example-{admitted:02d}');admitted+=1
assert admitted>=25

for i,source in enumerate(cases):
    entry=FILES/f'case-{i:02d}.origin';entry.write_bytes(('// Unicode 🧪 বাংলা\r\n'+source).encode('utf-8'));pair(entry,f'case-{i:02d}')

# Only host options are accepted; compiled programs cannot load source/IR.
probe=Path(receipts[0]['executable'])
for flags in [['--json','--json'],['--metrics','--metrics'],['--allow-read'],['file.origin'],['--ir-vm']]:
    rejected=subprocess.run([str(probe),*flags],capture_output=True,timeout=45)
    assert rejected.returncode==2 and b'usage:' in rejected.stderr
missing=OUT/'missing-grant-root'
a_code,a=run('invalid-grant-ast',[binary(),'project-run',ROOT/'examples/algorithms.origin','--allow-read',missing],1)
_,b=run('invalid-grant-native',[probe,'--allow-read',missing],1)
assert comparable(a)==comparable(b)

# Physical file effects, including failure exits, compare fresh grant trees.
writer=ROOT/'examples/writers/main.origin';writer_exe=native(writer,'writer')
physical=0
for label,data in [('valid',b'1\n2\n3\n'),('row-error',b'1\nbad\n2\n'),('utf8-error',b'1\n\xff\n')]:
    values=[]
    for engine in ['ast','native']:
        tree=OUT/(label+'-'+engine);reads=tree/'reads';writes=tree/'writes'
        (reads/'inbox').mkdir(parents=True,exist_ok=True);(writes/'outbox').mkdir(parents=True,exist_ok=True)
        (reads/'inbox/input.txt').write_bytes(data);dest=writes/'outbox/report.txt';dest.unlink(missing_ok=True)
        command=[binary(),'project-run',writer] if engine=='ast' else [writer_exe]
        _,report=run(label+'-'+engine,[*command,'--metrics','--explicit-io','--allow-read',reads,'--allow-create',writes],0)
        assert report['io']['resources']['live_handles']==0
        values.append((comparable(report),dest.read_bytes()))
    assert values[0]==values[1],label;physical+=1
prefix='import "std:fs" as fs;import "std:result" as r;match fs.create_root(){r.Result::Ok{value:root}=>{'
suffix='}r.Result::Err{error:e}=>{print(e);}}'
write='match fs.write_text(writer,"prefix"){r.Result::Ok{value:n}=>{}r.Result::Err{error:e}=>{print(e.error);}}'
for label,exit in [('trap','assert(false);'),('missing-finish',''),('fuel','while true{}'),('break','break;'),('continue','continue;')]:
    body='using writer=fs.open_write_new(root,"out.txt"){'+write+exit+'}else failure{print(failure.error);}'
    if label in ['break','continue']:body='while true{'+body+'}'
    entry=FILES/(label+'.origin');entry.write_bytes(('// 🧪 বাংলা\n'+prefix+body+suffix).encode('utf-8'));exe=native(entry,label);values=[]
    for engine in ['ast','native']:
        tree=OUT/(label+'-root-'+engine);tree.mkdir(exist_ok=True);dest=tree/'out.txt';dest.unlink(missing_ok=True)
        command=[binary(),'project-run',entry] if engine=='ast' else [exe]
        _,report=run(label+'-'+engine,[*command,'--metrics','--explicit-io','--allow-create',tree],1)
        assert dest.read_bytes()==b'prefix' and report['io']['resources']['live_handles']==0
        values.append(comparable(report))
    assert values[0]==values[1],label;physical+=1

# Release observations compare identical logical work; no speed threshold.
release=ROOT/'target/release'/('origin.exe' if os.name=='nt' else 'origin')
subprocess.run(['cargo','build','--offline','--locked','--release','--bins'],cwd=ROOT,capture_output=True,check=True,timeout=180)
measurements=[]
for size in [32,64,128]:
    entry=FILES/f'measure-{size}.origin';entry.write_text(f'fn work(n:Int)->Int{{let a=n+1;let b=n+2;let c=a+b;return c;}}var i=0;var sum=0;while i<{size}{{sum=sum+work(i);i=i+1;}}print(sum);',encoding='utf-8')
    exe=native(entry,'measure-'+str(size),True,release);times={'ast':[],'vm':[],'native':[]}
    for repetition in range(11):
        order=['ast','vm','native'] if repetition%2==0 else ['native','vm','ast'];reports=[]
        for engine in order:
            command=[exe] if engine=='native' else [release,'project-run',entry,*(['--ir-vm'] if engine=='vm' else [])]
            _,report=run(f'measurements/{engine}-{size}-{repetition:02d}',[*command,'--metrics'],0)
            assert report['output']==[str(size*size+2*size)];reports.append(comparable(report))
            if repetition>=2:times[engine].append(report['metrics']['elapsed_ns'])
        assert reports[0]==reports[1]==reports[2]
    measurements.append({'size':size,**{engine+'_ns':values for engine,values in times.items()},**{engine+'_median_ns':statistics.median(values) for engine,values in times.items()}})
folder=ARTIFACT_ROOT/'measurements';folder.mkdir(exist_ok=True)
(folder/'native.json').write_text(json.dumps({'platform':platform.platform(),'rustc':subprocess.check_output(['rustc','--version','--verbose'],text=True),'warmups':2,'samples':9,'admitted_examples':admitted,'focused_cases':len(cases),'physical_io_pairs':physical,'builds':receipts,'measurements':measurements},indent=2)+'\n',encoding='utf-8')
print(f'Native: {admitted} admitted examples, {len(cases)} focused cases, {physical} physical IO/cleanup pairs, locked builds and alternating release observations passed.')
