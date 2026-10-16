"""Build checked ORIGIN as native Rust control flow with the pinned local graph.

No language input is parsed by the resulting executable. Output is reviewable
generated Rust and a build receipt; Cargo uses offline, locked dependencies.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[1]

def sha(data):
    return hashlib.sha256(data).hexdigest()
def runtime_digest():
    paths=[ROOT/'Cargo.toml',ROOT/'Cargo.lock',*(ROOT/'compiler').rglob('*.rs')]
    manifest={p.relative_to(ROOT).as_posix():sha(p.read_bytes()) for p in sorted(paths)}
    return sha(json.dumps(manifest,sort_keys=True,separators=(',',':')).encode('utf-8'))

def build(entry, output, compiler=None, release=False):
    entry, output = Path(entry).resolve(), Path(output).resolve()
    if not output.is_relative_to(ROOT) or output == ROOT:
        raise ValueError('native build output must be a directory inside this workspace')
    output.mkdir(parents=True, exist_ok=True)
    executable = Path(compiler or ROOT/'target/debug'/('origin.exe' if os.name=='nt' else 'origin')).resolve()
    runtime_before=runtime_digest();compiler_before=sha(executable.read_bytes())
    emitted = subprocess.run([str(executable),'project-native',str(entry),'--json'],capture_output=True,timeout=60)
    if emitted.returncode or emitted.stderr:
        raise RuntimeError(f'native emission failed: {emitted.stdout[:2000]!r} {emitted.stderr[:2000]!r}')
    artifact=json.loads(emitted.stdout)
    if artifact['schema_version']!='origin.native/0.2' or artifact['runtime_abi']!='origin.native-runtime/2':
        raise ValueError('unsupported native source/ABI contract')
    (output/'emission.json').write_bytes(emitted.stdout)
    project=output/'build';(project/'src').mkdir(parents=True,exist_ok=True)
    source=artifact['rust_source'].encode('utf-8');(project/'src/main.rs').write_bytes(source)
    manifest='[package]\nname = "origin-native"\nversion = "0.0.0"\nedition = "2024"\npublish = false\n\n[dependencies]\norigin-lang = { path = '+json.dumps(str(ROOT),ensure_ascii=False)+' }\n\n[workspace]\n'
    (project/'Cargo.toml').write_text(manifest,encoding='utf-8',newline='\n')
    # Adding a local root package does not resolve or change any dependency.
    lock=(ROOT/'Cargo.lock').read_text(encoding='utf-8')
    (project/'Cargo.lock').write_text(lock+'\n[[package]]\nname = "origin-native"\nversion = "0.0.0"\ndependencies = ["origin-lang"]\n',encoding='utf-8',newline='\n')
    locked=(project/'Cargo.lock').read_bytes()
    command=['cargo','build','--offline','--locked','--manifest-path',str(project/'Cargo.toml'),'--target-dir',str(ROOT/'target/native'),'--message-format=json']
    if release:command.append('--release')
    completed=subprocess.run(command,cwd=ROOT,capture_output=True,timeout=300)
    (output/'build.stdout.log').write_bytes(completed.stdout);(output/'build.stderr.log').write_bytes(completed.stderr)
    if completed.returncode:raise RuntimeError(f'native Cargo build failed; see {output}/build.stderr.log')
    assert locked==(project/'Cargo.lock').read_bytes(),'locked native build modified dependency graph'
    assert runtime_before==runtime_digest(),'compiler/runtime source changed during native build'
    assert compiler_before==sha(executable.read_bytes()),'emitting compiler changed during native build'
    messages=[json.loads(line) for line in completed.stdout.splitlines() if line.startswith(b'{')]
    compiled=next(Path(m['executable']) for m in reversed(messages) if m.get('reason')=='compiler-artifact' and m.get('executable') and m['target']['name']=='origin-native')
    result=output/('program.exe' if os.name=='nt' else 'program');shutil.copy2(compiled,result)
    receipt={'schema_version':'origin.native-build/0.1','entry':str(entry),'executable':str(result),'profile':'release' if release else 'debug','compiler_sha256':compiler_before,'runtime_source_sha256':runtime_before,'generated_source_sha256':sha(source),'executable_sha256':sha(result.read_bytes()),'executable_bytes':result.stat().st_size,'workspace_lock_sha256':sha((ROOT/'Cargo.lock').read_bytes()),'command':command}
    (output/'receipt.json').write_text(json.dumps(receipt,indent=2)+'\n',encoding='utf-8')
    return receipt

if __name__=='__main__':
    parser=argparse.ArgumentParser(description=__doc__)
    parser.add_argument('entry',type=Path);parser.add_argument('--out',type=Path,default=ROOT/'artifacts/native-build');parser.add_argument('--compiler',type=Path);parser.add_argument('--release',action='store_true')
    options=parser.parse_args();print(json.dumps(build(options.entry,options.out,options.compiler,options.release),indent=2))
