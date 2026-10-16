"""Maintained closed schema for the provisional typed IR query. No loader/VM ABI."""
import json
import re
from pathlib import Path
ROOT=Path(__file__).resolve().parents[1]

def document():
    uint={"type":"integer","minimum":0,"maximum":4294967295}
    large={"type":"integer","minimum":0,"maximum":2**64-1}
    string={"type":"string"}
    boolean={"type":"boolean"}
    def ref(name):return {"$ref":"#/$defs/"+name}
    def array(item):return {"type":"array","items":item}
    def nullable(item):return {"anyOf":[item,{"type":"null"}]}
    def obj(**properties):return {"type":"object","required":list(properties),"additionalProperties":False,"properties":properties}
    def tagged(kind,**properties):return obj(kind={"const":kind},**properties)
    span={"$ref":"urn:origin:inspection:0.19#/$defs/span"}
    loc=ref("location")
    slot=ref("slot_id")
    fid=ref("function_id")
    tid=ref("type_id")
    nid=ref("node_id")
    field=ref("field_id")
    variant=ref("variant_id")
    decl=ref("declaration_id")
    param=ref("parameter_id")
    name={"type":"string","maxLength":256}
    symbol={"type":"string","maxLength":2048}
    types=[tagged(k) for k in ["int","bool","text","unit"]]+[tagged("list",element=tid),tagged("function",parameters=array(tid),result=tid),tagged("nominal",declaration=decl,arguments=array(tid)),tagged("parameter",parameter=param)]
    intrinsics=re.findall(r'^    ([A-Z]\w+),', (ROOT/'compiler/builtins.rs').read_text().split('pub enum TypeRule')[0],re.M)
    intrinsics=[re.sub(r'(?<!^)(?=[A-Z])','_',i).lower() for i in intrinsics]
    target={"oneOf":[tagged("function",function=fid,type_arguments=array(tid)),tagged("intrinsic",intrinsic={"enum":intrinsics}),tagged("slot",slot=slot)]}
    initializer=obj(field=field,value=nid,site=loc)
    capture=obj(source=slot,target=slot,site=loc)
    projection={"oneOf":[tagged("index",index=nid),tagged("field",field=field,site=loc)]}
    arm=obj(variant=variant,bindings=array(obj(field=field,slot=nullable(slot),site=loc,field_site=loc)),body=nid,location=loc,type_site=loc,variant_site=loc)
    ops=[tagged("int",value={"type":"integer","minimum":-2**63,"maximum":2**63-1}),tagged("bool",value=boolean),tagged("text",value=string),tagged("load",slot=slot,site=loc),tagged("function_reference",function=fid,type_arguments=array(tid),site=loc),tagged("closure",function=fid,captures=array(capture)),tagged("list",elements=array(nid)),tagged("index",collection=nid,index=nid),tagged("field",record=nid,field=field,site=loc),tagged("construct",declaration=decl,fields=array(initializer),site=loc,call_syntax=boolean),tagged("variant",variant=variant,fields=array(initializer),site=loc,type_site=loc),tagged("propagate",operand=nid,operator=loc,return_type=tid),tagged("unary",op={"enum":["negate","not"]},operand=nid),tagged("binary",op={"enum":["add","subtract","multiply","divide","remainder","and","or","equal","not_equal","less","less_equal","greater","greater_equal"]},left=nid,right=nid),tagged("call",target=target,arguments=array(nid),site=loc),tagged("bind",slot=slot,value=nid),tagged("assign",slot=slot,path=array(projection),value=nid,site=loc),tagged("block",statements=array(nid),locals=array(slot)),tagged("scope",body=nid),tagged("if",condition=nid,then_branch=nid,else_branch=nullable(nid)),tagged("while",condition=nid,body=nid),tagged("for",slot=slot,collection=nid,body=nid,site=loc),tagged("match",value=nid,arms=array(arm)),tagged("using",slot=slot,value=nid,body=nid,error=nullable(slot),error_site=loc,else_body=nid,protocol={"enum":["read","write"]}),tagged("break"),tagged("continue"),tagged("return",value=nullable(nid)),tagged("discard",value=nid)]
    defs={name:uint for name in ["source_id","type_id","function_id","slot_id","node_id","declaration_id","field_id","variant_id","parameter_id"]}
    defs.update(location=obj(source=ref("source_id"),span=span),type={"oneOf":types},operation={"oneOf":ops},source=obj(path=string,text=string,read_only=boolean),parameter=obj(symbol=symbol,owner=symbol,index={"type":"integer","minimum":0,"maximum":65535},name=name,location=loc),declaration=obj(symbol=symbol,name=name,runtime_name={"type":"string","maxLength":1281},kind={"enum":["record","enum","opaque","resource"]},location=loc,parameters=array(param),fields=array(field),variants=array(variant)),field=obj(symbol=symbol,name=name,owner={"oneOf":[obj(kind={"const":"record"},id=decl),obj(kind={"const":"variant"},id=variant)]},ty=tid,location=loc),variant=obj(symbol=symbol,name=name,declaration=decl,fields=array(field),location=loc),slot=obj(symbol=symbol,name=name,ty=tid,mutable=boolean,kind={"enum":["parameter","local","pattern","resource","capture","iteration"]},location=loc),function=obj(symbol=symbol,name=name,runtime_name={"type":"string","maxLength":1281},kind={"enum":["script","named","closure"]},location=loc,creator=nullable(fid),generic_parameters=array(param),signature=tid,parameters=array(slot),captures=array(slot),slots=array(ref("slot")),body=nid,nodes=obj(start=uint,end=uint),entry_only=boolean,resource_finalizer=boolean),node=obj(owner=fid,location=loc,ty=tid,operation=ref("operation")))
    result=obj(schema_version={"const":"origin.ir/0.2"},context={"enum":["standalone","project"]},entry=ref("source_id"),script=fid,sources=array(ref("source")),analysis_budget={"$ref":"urn:origin:inspection:0.19#/$defs/analysis_budget"},limits=obj(nodes=uint,types=uint),stats=obj(nodes=uint,types=uint,type_intern_hits=large,functions=uint,slots=uint,metadata_units=uint),types=array(ref("type")),parameters=array(ref("parameter")),declarations=array(ref("declaration")),fields=array(ref("field")),variants=array(ref("variant")),functions=array(ref("function")),nodes=array(ref("node")))
    return {"$schema":"https://json-schema.org/draft/2020-12/schema","$id":"urn:origin:ir:0.2","title":"ORIGIN provisional structured typed execution IR query",**result,"$defs":defs}

if __name__=='__main__':
    path=ROOT/'docs/schemas/ir.schema.json'
    path.write_text(json.dumps(document(),ensure_ascii=False,indent=2)+'\n',encoding='utf-8')
