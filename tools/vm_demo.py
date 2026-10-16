"""Independent direct-IR evaluator oracles, cleanup cases and release observations."""
import hashlib
import json
import os
from pathlib import Path
import platform
import statistics
import subprocess
from demo_support import ARTIFACT_ROOT,ROOT,binary

OUT=ARTIFACT_ROOT/'vm-demo';OUT.mkdir(parents=True,exist_ok=True)
FILES=OUT/'files';FILES.mkdir(exist_ok=True)
def save(name,value):
    path=OUT/(name+'.json');path.parent.mkdir(parents=True,exist_ok=True)
    path.write_text(json.dumps(value,ensure_ascii=False,indent=2)+'\n',encoding='utf-8');return value
def cli(name,*args,status=0,executable=None):
    r=subprocess.run([str(executable or binary()),*map(str,args),'--json'],capture_output=True,timeout=45)
    assert r.returncode==status and not r.stderr,(name,r.stdout[:1000],r.stderr)
    return save(name,json.loads(r.stdout))
def comparable(value):
    value=json.loads(json.dumps(value));value.pop('vm',None)
    if 'metrics' in value:value['metrics'].pop('elapsed_ns')
    return value
for i in range(48):
    bias=i%11;size=i%25
    source=f'// 🧪 বাংলা\nimport "std:list" as list;fn plus(n:Int)->Int{{return n+1;}}let bias={bias};let op=fn [bias](n:Int)->Int{{return plus(n)+bias;}};let sum=fn [](a:Int,b:Int)->Int{{return a+b;}};let values=list.map(range(0,{size}),op);print(list.fold(values,0,sum));'
    entry=FILES/f'oracle-{i:02d}.origin';entry.write_bytes(source.encode('utf-8'))
    a=cli(f'oracle-ast-{i:02d}','project-run',entry,'--metrics')
    b=cli(f'oracle-vm-{i:02d}','project-run',entry,'--ir-vm','--metrics')
    assert comparable(a)==comparable(b) and b['output']==[str(size*(size-1)//2+size*(bias+1))]
    assert 0<b['vm']['peak_slots']<=b['vm']['live_slot_limit']==65536

# Each engine gets a distinct fresh tree, including on failed executions.
for label,data in [('valid',b'1\n2\n3\n'),('row-error',b'1\nbad\n2\n'),('utf8-error',b'1\n\xff\n')]:
    pair=[]
    for engine in ['ast','vm']:
        folder=OUT/(label+'-'+engine);reads=folder/'reads';writes=folder/'writes'
        (reads/'inbox').mkdir(parents=True,exist_ok=True);(writes/'outbox').mkdir(parents=True,exist_ok=True)
        (reads/'inbox/input.txt').write_bytes(data);output=writes/'outbox/report.txt'
        if output.exists():output.unlink()
        flags=['--ir-vm'] if engine=='vm' else []
        result=cli(label+'-'+engine,'project-run',ROOT/'examples/writers/main.origin',*flags,'--metrics','--explicit-io','--allow-read',reads,'--allow-create',writes)
        pair.append((comparable(result),output.read_bytes()))
    assert pair[0]==pair[1]
    if label=='valid':assert pair[0][1]==b'1\n2\n3\nsum=6'
    else:assert pair[0][1]==b'1\n' and pair[0][0]['io']['resources']['aborted_writers']==1

prefix='import "std:fs" as fs;import "std:result" as r;match fs.create_root(){r.Result::Ok{value:root}=>{'
suffix='}r.Result::Err{error:e}=>{print(e);}}'
write='match fs.write_text(writer,"prefix"){r.Result::Ok{value:n}=>{}r.Result::Err{error:e}=>{print(e.error);}}'
for label,exit in [('trap','assert(false);'),('missing-finish',''),('fuel','while true{}'),('break','break;'),('continue','continue;')]:
    body='using writer=fs.open_write_new(root,"out.txt"){'+write+exit+'}else failure{print(failure.error);}'
    if label in ['break','continue']:body='while true{'+body+'}'
    entry=FILES/(label+'.origin');entry.write_bytes(('// Unicode 🧪 বাংলা\r\n'+prefix+body+suffix).encode('utf-8'))
    pair=[]
    for engine in ['ast','vm']:
        writes=OUT/(label+'-root-'+engine);writes.mkdir(exist_ok=True);output=writes/'out.txt'
        if output.exists():output.unlink()
        flags=['--ir-vm'] if engine=='vm' else []
        result=cli(label+'-'+engine,'project-run',entry,*flags,'--metrics','--explicit-io','--allow-create',writes,status=1)
        assert output.read_bytes()==b'prefix' and result['io']['resources']['live_handles']==0
        pair.append(comparable(result))
    assert pair[0]==pair[1]

# Measurements compare this release's AST and direct IR execution only.
# Compilation/lowering, subprocess startup and JSON transport are outside the
# reported interpreter interval. No timing threshold is a pass condition.
release=ROOT/'target/release'/('origin.exe' if os.name=='nt' else 'origin')
subprocess.run(['cargo','build','--offline','--locked','--release','--bins'],cwd=ROOT,capture_output=True,check=True,timeout=180)
measurements=[]
for size in [32,64,128]:
    source=f'fn work(n:Int)->Int{{let a=n+1;let b=n+2;let c=a+b;return c;}}var i=0;var sum=0;while i<{size}{{sum=sum+work(i);i=i+1;}}print(sum);'
    entry=FILES/f'measure-{size}.origin';entry.write_bytes(source.encode('utf-8'))
    values={'ast':[],'vm':[]}
    for repetition in range(11):
        order=['ast','vm'] if repetition%2==0 else ['vm','ast']
        reports={}
        for engine in order:
            flags=['--ir-vm'] if engine=='vm' else []
            value=cli(f'measurements/{engine}-{size}-{repetition:02d}','run',entry,*flags,'--metrics',executable=release)
            assert value['output']==[str(size*size+2*size)]
            reports[engine]=value
            if repetition>=2:values[engine].append(value['metrics']['elapsed_ns'])
        assert comparable(reports['ast'])==comparable(reports['vm'])
    measurements.append({'size':size,'ast_ns':values['ast'],'vm_ns':values['vm'],'ast_median_ns':statistics.median(values['ast']),'vm_median_ns':statistics.median(values['vm'])})
folder=ARTIFACT_ROOT/'measurements';folder.mkdir(exist_ok=True)
(folder/'vm.json').write_text(json.dumps({'release_binary':str(release),'release_sha256':hashlib.sha256(release.read_bytes()).hexdigest(),'platform':platform.platform(),'python':platform.python_version(),'warmups':2,'samples':9,'measurements':measurements,'oracles':48,'physical_io_pairs':8},indent=2)+'\n',encoding='utf-8')
print('Direct IR: 48 output/metering pairs, 8 physical IO/cleanup pairs and alternating release observations passed.')
