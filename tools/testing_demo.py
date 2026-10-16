"""Independent test-command consumers and frozen-source/physical-IO oracles."""
import json
from pathlib import Path
import subprocess
from demo_support import ROOT,ARTIFACT_ROOT,binary

OUT=ARTIFACT_ROOT/'testing-demo';OUT.mkdir(parents=True,exist_ok=True)
def run(label,root,*flags,status=0):
    result=subprocess.run([str(binary()),'test',str(root),*map(str,flags),'--json'],capture_output=True,timeout=60)
    assert result.returncode==status and not result.stderr,(label,result.stdout[:2000],result.stderr[:2000])
    report=json.loads(result.stdout);(OUT/(label+'.json')).write_text(json.dumps(report,ensure_ascii=False,indent=2)+'\n',encoding='utf-8');return report
def compare(report):
    report=json.loads(json.dumps(report));report.pop('engine',None);report['usage'].pop('trace_bytes',None)
    for case in report.get('cases',[]):
        outcome=case['outcome'];outcome.pop('vm',None)
        if 'metrics' in outcome:outcome['metrics'].pop('elapsed_ns')
    return report
engines={'ast':[],'vm':['--ir-vm'],'reference':['--ir-reference']}
reports=[run('example-'+name,ROOT/'examples/testing',*flags,'--metrics') for name,flags in engines.items()]
assert all(compare(r)==compare(reports[0]) for r in reports)
assert reports[0]['summary']=={'total':2,'passed':2,'failed':0,'skipped':0}
root=OUT/'failures';root.mkdir(exist_ok=True)
for name,source in [('a.test.origin','let n:Int=true;'),('b.test.origin','// 🧪 বাংলা\r\nassert(false);'),('c.test.origin','while true{}'),('d.test.origin','assert(true);')]:
    (root/name).write_bytes(source.encode('utf-8'))
reports=[run('failures-'+name,root,*flags,'--metrics',status=1) for name,flags in engines.items()]
assert all(compare(r)==compare(reports[0]) for r in reports)
assert reports[0]['summary']=={'total':4,'passed':1,'failed':3,'skipped':0}
fast=run('fail-fast',root,'--fail-fast','--metrics',status=1)
assert fast['status']=='stopped' and fast['summary']=={'total':4,'passed':0,'failed':1,'skipped':3}
assert all(c['outcome']=={'kind':'skipped','reason':'fail_fast'} for c in fast['cases'][1:])
empty=OUT/'empty';empty.mkdir(exist_ok=True)
assert run('empty',empty,status=1)['diagnostics'][0]['code']=='E0813'
assert run('missing-root',OUT/'not-a-directory',status=1)['diagnostics'][0]['code']=='E0810'
assert run('invalid-grant',ROOT/'examples/testing','--allow-read',OUT/'not-a-directory',status=1)['diagnostics'][0]['code']=='E0902'

# Test A creates B's previously missing import. B must still compile against the
# original frozen read failure, rather than observe A's new source file.
freeze='import "std:io" as io;match io.write_text_new("created.origin","fn n()->Int{return 42;}"){io.WriteResult::Ok{bytes:n}=>{assert(n>0);}io.WriteResult::Err{error:e,created:c,bytes:n}=>{assert(false);}}'
values=[]
for name,flags in engines.items():
    tree=OUT/('frozen-'+name);tree.mkdir(exist_ok=True);(tree/'created.origin').unlink(missing_ok=True)
    (tree/'a.test.origin').write_text(freeze,encoding='utf-8');(tree/'b.test.origin').write_text('import "created.origin" as created;print(created.n());',encoding='utf-8')
    report=run('frozen-'+name,tree,*flags,'--metrics','--allow-create',tree,status=1)
    assert (tree/'created.origin').read_text()=='fn n()->Int{return 42;}'
    assert report['summary']=={'total':2,'passed':1,'failed':1,'skipped':0}
    assert report['cases'][1]['outcome']['phase']=='compile' and 'created.origin' in report['input_errors'] and 'created.origin' not in report['sources']
    values.append(compare(report))
assert values[0]==values[1]==values[2]

prefix='import "std:fs" as fs;import "std:result" as r;match fs.read_root(){r.Result::Ok{value:root}=>{using file=fs.open_read(root,"input.txt"){'
suffix='}else e{assert(false);}}r.Result::Err{error:e}=>{assert(false);}}'
values=[]
for name,flags in engines.items():
    tree=OUT/('resources-'+name);tree.mkdir(exist_ok=True);(tree/'input.txt').write_bytes(b'one\ntwo\n')
    (tree/'a.test.origin').write_text(prefix+'assert(false);'+suffix,encoding='utf-8');(tree/'b.test.origin').write_text(prefix+'assert(true);'+suffix,encoding='utf-8')
    report=run('resources-'+name,tree,*flags,'--metrics','--explicit-io','--allow-read',tree,status=1)
    assert report['summary']=={'total':2,'passed':1,'failed':1,'skipped':0}
    for case in report['cases']:
        io=case['outcome']['io'];assert io['resources']['opened_handles']==io['resources']['closed_handles']==1 and io['resources']['live_handles']==0
        assert io['authority']['events'][0]['scope']==1 and io['resources']['events'][0]['resource']==1
    values.append(compare(report))
assert values[0]==values[1]==values[2]

# The CLI's human summary, actual exit status and flag validation are part of
# the user workflow, separate from matching its machine JSON.
human=subprocess.run([str(binary()),'test',str(ROOT/'examples/testing')],capture_output=True,timeout=60)
assert human.returncode==0 and not human.stderr and b'2 passed; 0 failed; 0 skipped; 2 total' in human.stdout
for flags in [['--fail-fast','--fail-fast'],['--metrics','--metrics'],['--ir-vm','--ir-reference'],['--allow-read'],['--unknown']]:
    result=subprocess.run([str(binary()),'test',str(root),*flags],capture_output=True,timeout=45);assert result.returncode==2 and b'usage:' in result.stderr
print('Test workflow: three-engine source/error/metric comparisons, fail-fast/empty/grant/flag failures, frozen missing imports and fresh resource ledgers passed.')
