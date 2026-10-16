"""Independent typed-IR consumer and reference-roundtrip execution/IO oracles."""
import json
import subprocess
from demo_support import ARTIFACT_ROOT,ROOT,binary

OUT=ARTIFACT_ROOT/'ir-demo'
OUT.mkdir(parents=True,exist_ok=True)
FILES=OUT/'files'
FILES.mkdir(exist_ok=True)

def call(name,*args,status=0):
    r=subprocess.run([str(binary()),*map(str,args),'--json'],capture_output=True,timeout=45)
    assert r.returncode==status and not r.stderr,(name,r.stdout[:1000],r.stderr)
    value=json.loads(r.stdout)
    (OUT/(name+'.json')).write_text(json.dumps(value,ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
    return value

def inspect_ir(document):
    assert document['schema_version']=='origin.ir/0.2'
    types=document['types'];functions=document['functions'];nodes=document['nodes']
    assert document['stats']['types']==len(types)
    assert len({json.dumps(t,sort_keys=True) for t in types})==len(types)
    for i,t in enumerate(types):
        edges=([t['element']] if t['kind']=='list' else t['parameters']+[t['result']] if t['kind']=='function' else t.get('arguments',[]))
        assert all(type(e) is int and 0<=e<i for e in edges)
    def token(site):
        raw=document['sources'][site['source']]['text'].encode('utf-8')
        return raw[site['span']['start']:site['span']['end']].decode('utf-8')
    for f in functions:
        signature=types[f['signature']]
        assert signature['kind']=='function'
        assert [f['slots'][s]['ty'] for s in f['parameters']]==signature['parameters']
        assert nodes[f['body']]['operation']['kind']=='block'
        assert f['body']==f['nodes']['end']-1
        for s in f['slots']:assert token(s['location'])==s['name']
    direct=indirect=captures=0
    for i,node in enumerate(nodes):
        f=functions[node['owner']];op=node['operation'];kind=op['kind']
        assert f['nodes']['start']<=i<f['nodes']['end']
        assert node['location']['source']==f['location']['source']
        if kind=='load':
            s=f['slots'][op['slot']];assert node['ty']==s['ty'] and token(op['site'])==s['name']
        if kind=='call':
            target=op['target']
            if target['kind']=='function':
                g=functions[target['function']];assert token(op['site'])==g['name']
                assert len(target['type_arguments'])==len(g['generic_parameters']);direct+=1
            elif target['kind']=='slot':assert token(op['site'])==f['slots'][target['slot']]['name'];indirect+=1
        if kind=='closure':
            g=functions[op['function']];assert g['creator']==node['owner']
            for binding in op['captures']:
                a=f['slots'][binding['source']];b=g['slots'][binding['target']]
                assert a['symbol']==b['symbol'] and a['ty']==b['ty'] and not b['mutable'];captures+=1
    assert document['stats']['type_intern_hits']>0
    return {'nodes':len(nodes),'unique_types':len(types),'direct_calls':direct,'indirect_calls':indirect,'captures':captures}

source='// 🧪 বাংলা\nimport "std:list" as list;fn identity<T>(v:T)->T{return v;}fn phantom<T>()->Int{return 3;}fn make<T>(value:T)->Fn()->T{return fn [value]()->T{return value;};}let n=identity(4);let add=fn [n](x:Int)->Int{return x+n;};let xs=list.map([1,2,3],add);let get=make(xs);print(get());print(phantom::<Text>());'
entry=FILES/'main.origin'
entry.write_bytes(source.encode('utf-8'))
document=call('ir','project-ir',entry)
counts=inspect_ir(document)
inspection=call('inspection','project-inspect',entry)
modules={m['path']:m for m in inspection['modules']}
def source_type(t):
    if isinstance(t,str):return t.lower()
    kind,data=next(iter(t.items()))
    if kind=='List':return ('list',source_type(data))
    if kind=='Function':return ('function',tuple(map(source_type,data['parameters'])),source_type(data['result']))
    if kind=='Parameter':return ('parameter',data['id'])
    return (kind.lower(),data['id'],tuple(map(source_type,data.get('arguments',[]))))
memo={}
def ir_type(index):
    if index in memo:return memo[index]
    t=document['types'][index];kind=t['kind']
    if kind=='list':value=('list',ir_type(t['element']))
    elif kind=='function':value=('function',tuple(map(ir_type,t['parameters'])),ir_type(t['result']))
    elif kind=='parameter':value=('parameter',document['parameters'][t['parameter']]['symbol'])
    elif kind=='nominal':
        decl=document['declarations'][t['declaration']]
        value=(decl['kind'],decl['symbol'],tuple(map(ir_type,t['arguments'])))
    else:value=kind
    memo[index]=value;return value
references={p:{(r['span']['start'],r['span']['end']):r['symbol_id'] for r in m['semantic']['references']} for p,m in modules.items()}
expressions={p:{(r['span']['start'],r['span']['end']):source_type(r['ty']) for r in m['semantic']['expressions']} for p,m in modules.items()}
expression_kinds={'int','bool','text','load','function_reference','closure','list','index','field','construct','variant','propagate','unary','binary','call'}
for node in document['nodes']:
    loc=node['location'];path=document['sources'][loc['source']]['path'];op=node['operation']
    if op['kind'] in expression_kinds:assert ir_type(node['ty'])==expressions[path][(loc['span']['start'],loc['span']['end'])]
    if op['kind']=='load':symbol=document['functions'][node['owner']]['slots'][op['slot']]['symbol']
    elif op['kind']=='function_reference':symbol=document['functions'][op['function']]['symbol']
    elif op['kind']=='call' and op['target']['kind']=='function':symbol=document['functions'][op['target']['function']]['symbol']
    else:continue
    site=op['site']['span'];assert symbol==references[path][(site['start'],site['end'])]
assert counts['captures']>=2 and counts['direct_calls'] and counts['indirect_calls']
assert any(document['types'][t]['kind']=='text' for n in document['nodes'] if n['operation']['kind']=='call' and n['operation']['target']['kind']=='function' and document['functions'][n['operation']['target']['function']]['name']=='phantom' for t in n['operation']['target']['type_arguments'])
before=call('execution','project-run',entry,'--metrics')
after=call('reference-execution','project-run',entry,'--ir-reference','--metrics')
for report in [before,after]:report['metrics'].pop('elapsed_ns')
assert before==after and after['output']==['[5, 6, 7]','3']
for i in range(24):
    bias=i%9;size=i%19
    text=f'import "std:list" as list;let bias={bias};let op=fn [bias](x:Int)->Int{{return x+bias;}};print(list.map(range(0,{size}),op));'
    case=FILES/f'case{i}.origin';case.write_bytes(text.encode('utf-8'))
    a=call(f'oracle-ast-{i:02d}','project-run',case)
    b=call(f'oracle-ir-{i:02d}','project-run',case,'--ir-reference')
    assert a==b and a['output']==['['+', '.join(str(n+bias) for n in range(size))+']']

# Physical IO uses separate fresh roots for each execution, never repeats a
# create in the original directory. Compare ledgers and actual bytes.
io=[]
for mode in ['ast','ir']:
    root=OUT/('io-'+mode)
    reads=root/'reads';writes=root/'writes'
    (reads/'inbox').mkdir(parents=True,exist_ok=True)
    (writes/'outbox').mkdir(parents=True,exist_ok=True)
    (reads/'inbox/input.txt').write_bytes(b'1\n2\n3\n')
    output=writes/'outbox/report.txt'
    if output.exists():output.unlink()
    flags=['--ir-reference'] if mode=='ir' else []
    value=call('io-'+mode,'project-run',ROOT/'examples/writers/main.origin',*flags,'--explicit-io','--allow-read',reads,'--allow-create',writes)
    assert value['output']==['sum=6'] and output.read_bytes()==b'1\n2\n3\nsum=6'
    io.append((json.loads(json.dumps(value).replace(str(reads),'READ').replace(str(writes),'WRITE')),output.read_bytes()))
assert io[0]==io[1]
# A returned row error aborts the owned writer and retains the written prefix.
partial=[]
for mode in ['ast','ir']:
    root=OUT/('partial-'+mode);reads=root/'reads';writes=root/'writes'
    (reads/'inbox').mkdir(parents=True,exist_ok=True);(writes/'outbox').mkdir(parents=True,exist_ok=True)
    (reads/'inbox/input.txt').write_bytes(b'1\nbad\n2\n')
    output=writes/'outbox/report.txt'
    if output.exists():output.unlink()
    flags=['--ir-reference'] if mode=='ir' else []
    value=call('partial-'+mode,'project-run',ROOT/'examples/writers/main.origin',*flags,'--explicit-io','--allow-read',reads,'--allow-create',writes)
    assert output.read_bytes()==b'1\n' and value['io']['resources']['aborted_writers']==1
    partial.append(value)
assert partial[0]==partial[1]
trap='// Unicode 🧪 বাংলা\nlet f=fn [](x:Int)->Int{return x/0;};print(f(2));'
bad=FILES/'trap.origin';bad.write_bytes(trap.encode('utf-8'))
a=call('trap-ast','run',bad,'--metrics',status=1)
b=call('trap-ir','run',bad,'--ir-reference','--metrics',status=1)
for report in [a,b]:report['metrics'].pop('elapsed_ns')
assert a==b
assert entry.read_bytes()==source.encode('utf-8')
measurements=ARTIFACT_ROOT/'measurements';measurements.mkdir(exist_ok=True)
(measurements/'ir.json').write_text(json.dumps({**counts,'source_bytes':len(source.encode('utf-8')),'ir_json_bytes':len(json.dumps(document,separators=(',',':'),ensure_ascii=False).encode('utf-8')),'io_ledger_and_file_bytes_equal':True,'seeded_pairs':24},indent=2)+'\n',encoding='utf-8')
print('Typed IR tables/frames/instantiations, 24 seeded output pairs, Unicode trap metrics and granted reader/writer IO roundtrip passed.')
