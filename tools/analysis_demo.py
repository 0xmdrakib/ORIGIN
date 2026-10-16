"""Independent CLI/framed-LSP admission, repair and metadata-counter checks."""
import json
import subprocess
from demo_support import ARTIFACT_ROOT, binary
from editor_demo import frame, read_frames, request, notify, position, offset

OUT=ARTIFACT_ROOT / "analysis-demo"
OUT.mkdir(parents=True,exist_ok=True)
FILES=OUT / "files"
FILES.mkdir(exist_ok=True)

def save(name,value):
    path=OUT / (name+".json")
    path.write_text(json.dumps(value,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
    return path

def call(name,command,source,success=True,extra=()):
    path=FILES / (name+".origin")
    path.write_bytes(source.encode("utf-8"))
    result=subprocess.run([str(binary()),command,str(path),*map(str,extra),"--json"],capture_output=True,timeout=45)
    assert (result.returncode==0)==success,(name,result.stderr,result.stdout[:1000])
    value=json.loads(result.stdout);save(name,value);return value

def rejected(name,source,code,command="check"):
    value=call(name,command,source,False)
    assert value["schema_version"]=="origin.diagnostics/0.17"
    assert any(d["code"]==code for d in value["diagnostics"]),(name,value)
    return value

source="// Unicode 🧪 বাংলা\nrecord Row{value:Int}\n"+"".join(f"fn f{i}(v:Row)->Row{{return v;}}\n" for i in range(25))+"print(f24(Row(value:7)).value);\n"
inspection=call("inspection","inspect",source)
assert inspection["schema_version"]=="origin.inspection/0.19"
budget=inspection["analysis_budget"]
assert budget["limits"]=={"identity_units":33554432,"type_bytes":33554432}
for key in ["identity_units","type_bytes"]:assert 0<budget[key]<=budget["limits"][key]
call("project-inspection","project-inspect",source)
execution=call("execution","run",source,extra=("--metrics",))
assert execution["output"]==["7"]
long_name="a"*256
accepted=f"let {long_name}=7; print({long_name});\n"
assert call("accepted-name","run",accepted)["output"]==["7"]
rejected("long-name",f"let {long_name}a=7;","E0007")
recovery=call("recovery","recover",f"let {long_name}a=7; print(2);",False)
assert recovery["schema_version"]=="origin.syntax-recovery/0.12"
assert any(d["code"]=="E0007" for d in recovery["diagnostics"])
assert b"".join(recovery["source"].encode("utf-8")[t["span"]["start"]:t["span"]["end"]] for t in recovery["tokens"])==recovery["source"].encode("utf-8")
rejected("token-budget",";"*262144,"E0008")
rejected("long-import",'import "'+"a"*4096+'.origin" as other;','E0501',"project-check")
rejected("reserved-import",'import "CON.origin" as other;','E0501',"project-check")
ty="Int"
for _ in range(8):ty=f"Fn({ty},{ty})->{ty}"
rejected("compound-signature",f"fn consume(value:{ty}){{}}","E0296")

main=FILES / "main.origin"
clean="// Unsaved 🧪 বাংলা\nlet x=7; print(x);\n"
main.write_bytes(clean.encode("utf-8"))
uri=main.as_uri()
invalid=f"// Unsaved 🧪 বাংলা\nlet {long_name}a=7;\n"
target={"textDocument":{"uri":uri},"position":position(clean,clean.index("x="))}
messages=[request(1,"initialize",{"rootUri":FILES.as_uri(),"initializationOptions":{"entry":"main.origin"},"capabilities":{"workspace":{"workspaceEdit":{"documentChanges":True}},"textDocument":{"publishDiagnostics":{"versionSupport":True}}}}),notify("initialized",{}),
notify("textDocument/didOpen",{"textDocument":{"uri":uri,"languageId":"origin","version":1,"text":invalid}}),
request(2,"textDocument/documentSymbol",{"textDocument":{"uri":uri}}),
notify("textDocument/didChange",{"textDocument":{"uri":uri,"version":2},"contentChanges":[{"text":clean}]}),
request(3,"textDocument/documentSymbol",{"textDocument":{"uri":uri}}),
request(4,"textDocument/rename",{**target,"newName":long_name+"a"}),
request(5,"textDocument/rename",{**target,"newName":long_name}),
request(6,"origin/effects",{}),request(7,"shutdown",None),notify("exit",None)]
result=subprocess.run([str(binary("origin-lsp")),"--stdio"],input=b"".join(map(frame,messages)),capture_output=True,timeout=45)
assert result.returncode==0 and not result.stderr,result.stderr
replies=read_frames(result.stdout)
(OUT / "lsp-transcript.txt").write_text(json.dumps(replies,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
by_id={r["id"]:r for r in replies if "id" in r}
assert by_id[2]["result"]==[] and "error" in by_id[4]
assert "result" in by_id[3] and any(s["name"]=="x" for s in by_id[3]["result"])
diagnostics=[r["params"] for r in replies if r.get("method")=="textDocument/publishDiagnostics" and r["params"]["uri"]==uri]
assert any(d.get("version")==1 and any(e["code"]=="E0007" for e in d["diagnostics"]) for d in diagnostics)
assert any(d.get("version")==2 and d["diagnostics"]==[] for d in diagnostics)
changes=by_id[5]["result"]["documentChanges"]
assert len(changes)==1 and changes[0]["textDocument"]["version"]==2
renamed=clean
for edit in sorted(changes[0]["edits"],key=lambda e:offset(clean,e["range"]["start"]),reverse=True):
    start,end=offset(clean,edit["range"]["start"]),offset(clean,edit["range"]["end"])
    assert clean[start:end]=="x" and edit["newText"]==long_name
    renamed=renamed[:start]+edit["newText"]+renamed[end:]
assert call("renamed-execution","run",renamed)["output"]==["7"]
save("lsp-effects",by_id[6]["result"])
assert main.read_bytes()==clean.encode("utf-8")
report={"source_bytes":len(source.encode("utf-8")),"inspection_json_bytes":len(json.dumps(inspection,separators=(",",":"),ensure_ascii=False).encode("utf-8")),"analysis_budget":budget,"identifier_boundary":256,"token_limit":262144,"lsp_owned_version":2,"source_file_unchanged":True}
measurements=ARTIFACT_ROOT / "measurements"
measurements.mkdir(exist_ok=True)
(measurements / "analysis.json").write_text(json.dumps(report,indent=2)+"\n",encoding="utf-8")
print("CLI admission/counters, lossless recovery, Unicode LSP rejection/repair and 256-byte checked rename passed.")
