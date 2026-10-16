use origin_lang::{
    compile,
    ir::{self, Operation},
    project,
};
use std::path::Path;

#[test]
fn every_admitted_example_lowers_including_bundled_source() {
    fn visit(path: &Path, accepted: &mut usize) {
        for item in std::fs::read_dir(path).unwrap() {
            let path = item.unwrap().path();
            if path.is_dir() {
                visit(&path, accepted);
            } else if path.extension().is_some_and(|x| x == "origin")
                && let Ok(p) = project::load(&path)
            {
                let lowered = p
                    .lower_ir()
                    .unwrap_or_else(|e| panic!("{}: {e:?}", path.display()));
                lowered.validate().unwrap();
                let before = p.run().map_err(|e| (e.path, *e.diagnostic));
                let after = lowered.run_reference().map_err(|e| (e.path, e.diagnostic));
                assert_eq!(before, after, "{}", path.display());
                let direct = lowered.run().map_err(|e| (e.path, e.diagnostic));
                let expected = p.run().map_err(|e| (e.path, *e.diagnostic));
                assert_eq!(expected, direct, "direct IR: {}", path.display());
                *accepted += 1;
            }
        }
    }
    let mut accepted = 0;
    visit(Path::new("examples"), &mut accepted);
    assert!(accepted >= 25, "{accepted}");
}
#[test]
fn generic_calls_references_and_closure_frames_are_resolved() {
    let source = "fn identity<T>(v:T)->T{return v;}fn phantom<T>()->Int{return 4;}fn factory<T>(v:T)->Fn()->T{return fn [v]()->T{return v;};}let n=identity(7);let f:Fn(Int)->Int=fn identity;let c=factory(9);print(f(n)+c()+phantom::<Text>());";
    let c = compile(source).unwrap();
    let ir = c.lower_ir().unwrap();
    let doc = ir.document();
    assert_eq!(ir.run_reference().unwrap(), c.run().unwrap());
    assert_eq!(ir.run().unwrap(), c.run().unwrap());
    assert!(doc.stats.type_intern_hits > 0);
    assert!(doc.nodes.iter().any(|n|matches!(&n.operation,Operation::Call{target:ir::CallTarget::Function{type_arguments,..},..} if !type_arguments.is_empty())));
    assert!(doc.nodes.iter().any(|n|matches!(&n.operation,Operation::FunctionReference{type_arguments,..} if !type_arguments.is_empty())));
    let closure = doc
        .functions
        .iter()
        .find(|f| f.kind == ir::FunctionKind::Closure)
        .unwrap();
    assert_eq!(closure.captures.len(), 1);
    assert_eq!(closure.generic_parameters.len(), 1);
    assert!(!closure.slots[closure.captures[0].0 as usize].mutable);
}

#[test]
fn reference_roundtrip_preserves_failures_and_logical_metrics() {
    for source in [
        "let x=[1,2]; print(x[0]);print(x[8]);",
        "fn f(n:Int)->Int{if n==0{return 1;}return f(n-1)+n;} print(f(6));",
        "var n=0;while n<5{n=n+1;if n==2{continue;}if n==4{break;}print(n);}",
        "print(9223372036854775807+1);",
        "assert(false);",
        "let f=fn [](n:Int)->Int{return n/0;};print(f(1));",
        "print(false && 1/0==0);",
        "record Empty{} print(Empty());",
    ] {
        let c = compile(source).unwrap();
        let ir = c.lower_ir().unwrap();
        let expected = c.run_measured();
        let actual =
            ir.run_reference_measured_with_io(&mut origin_lang::host_io::IoHost::default());
        assert_eq!(
            expected.result,
            actual.result.map_err(|e| e.diagnostic),
            "{source}"
        );
        let mut a = serde_json::to_value(expected.metrics).unwrap();
        let mut b = serde_json::to_value(actual.metrics).unwrap();
        a.as_object_mut().unwrap().remove("elapsed_ns");
        b.as_object_mut().unwrap().remove("elapsed_ns");
        assert_eq!(a, b, "{source}");
        let direct = ir.run_measured_with_io(
            &mut origin_lang::host_io::IoHost::default(),
            ir::VmLimits::default(),
        );
        assert_eq!(
            c.run(),
            direct.result.map_err(|e| e.diagnostic),
            "direct: {source}"
        );
        let mut metrics = serde_json::to_value(direct.metrics).unwrap();
        metrics.as_object_mut().unwrap().remove("elapsed_ns");
        assert_eq!(a, metrics, "direct metrics: {source}");
    }
}
#[test]
fn lowering_limits_are_inclusive_and_source_cannot_raise_them() {
    let c = compile("let x=1;print(x);").unwrap();
    let ir = c.lower_ir().unwrap();
    let d = ir.document();
    c.lower_ir_with_limits(ir::Limits {
        nodes: d.stats.metadata_units,
        types: d.stats.types,
    })
    .unwrap();
    for limits in [
        ir::Limits {
            nodes: d.stats.metadata_units - 1,
            types: d.stats.types,
        },
        ir::Limits {
            nodes: d.stats.metadata_units,
            types: d.stats.types - 1,
        },
    ] {
        assert_eq!(
            c.lower_ir_with_limits(limits).unwrap_err().diagnostic.code,
            "E0701"
        );
    }
}

#[test]
fn corrupted_ids_types_capture_edges_and_source_ranges_are_rejected() {
    let ir = compile("let x=1;let f=fn [x](n:Int)->Int{return n+x;};print(f(2));")
        .unwrap()
        .lower_ir()
        .unwrap();
    let base = ir.document();
    let mut bad = base.clone();
    bad.nodes[0].location.span.end = usize::MAX;
    assert!(ir::validate_document(&bad).is_err());
    let mut bad = base.clone();
    bad.functions[0].body = ir::NodeId(u32::MAX);
    assert!(ir::validate_document(&bad).is_err());
    let mut bad = base.clone();
    bad.types.push(base.types[0].clone());
    bad.stats.types += 1;
    assert!(ir::validate_document(&bad).is_err());
    let mut bad = base.clone();
    let n = bad
        .nodes
        .iter_mut()
        .find(|n| matches!(n.operation, Operation::Load { .. }))
        .unwrap();
    if let Operation::Load { slot, .. } = &mut n.operation {
        *slot = ir::SlotId(u32::MAX);
    }
    assert!(ir::validate_document(&bad).is_err());
    let mut bad = base.clone();
    let n = bad
        .nodes
        .iter_mut()
        .find(|n| matches!(n.operation, Operation::Closure { .. }))
        .unwrap();
    if let Operation::Closure { captures, .. } = &mut n.operation {
        captures[0].source = ir::SlotId(u32::MAX);
    }
    assert!(ir::validate_document(&bad).is_err());
    let mut bad = base.clone();
    let n = bad
        .nodes
        .iter_mut()
        .find(|n| matches!(n.operation, Operation::Block { .. }))
        .unwrap();
    if let Operation::Block { statements, .. } = &mut n.operation
        && let Some(first) = statements.first().copied()
    {
        statements.push(first);
    }
    assert!(ir::validate_document(&bad).is_err());
}

#[test]
fn seeded_generic_closure_collection_programs_match_reference_outputs() {
    for seed in 0..64 {
        let source = format!(
            "import \"std:list\" as list;fn make<T>(value:T)->Fn()->T{{return fn [value]()->T{{return value;}};}}let bias={};let op=fn [bias](x:Int)->Int{{return x+bias;}};let values=list.map(range(0,{}),op);let keep=fn [](x:Int)->Bool{{return x%2==0;}};let filtered=list.filter(values,keep);let sum=fn [](a:Int,b:Int)->Int{{return a+b;}};let get=make(list.fold(filtered,0,sum));print(get());",
            seed % 11,
            seed % 25
        );
        let p = project::compile_project(
            "main.origin",
            &std::collections::BTreeMap::from([("main.origin".into(), source)]),
        )
        .unwrap();
        assert_eq!(
            p.run().unwrap(),
            p.lower_ir().unwrap().run_reference().unwrap()
        );
        assert_eq!(p.run().unwrap(), p.lower_ir().unwrap().run().unwrap());
    }
}

#[test]
fn maximum_module_and_identifier_lengths_preserve_display_and_runtime_identities() {
    let path = [
        "a".repeat(255),
        "b".repeat(255),
        "c".repeat(255),
        "d".repeat(247),
        "a.origin".into(),
    ]
    .join("/");
    let name = "R".repeat(256);
    let sources = std::collections::BTreeMap::from([
        (
            "main.origin".into(),
            format!("import \"{path}\" as m;print(m.make());"),
        ),
        (
            path.clone(),
            format!("record {name}{{}}fn make()->{name}{{return {name}();}}"),
        ),
    ]);
    let p = project::compile_project("main.origin", &sources).unwrap();
    let lowered = p.lower_ir().unwrap();
    let symbol = p.modules()[&path]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == name)
        .unwrap();
    let origin_lang::syntax::Type::Record { name: display, .. } = symbol.ty.as_ref().unwrap()
    else {
        panic!("record type");
    };
    assert_eq!(display.len(), 1282);
    assert_eq!(
        lowered
            .document()
            .declarations
            .iter()
            .find(|d| d.name == name)
            .unwrap()
            .runtime_name
            .len(),
        1281
    );
    assert_eq!(p.run().unwrap(), lowered.run_reference().unwrap());
    assert_eq!(p.run().unwrap(), lowered.run().unwrap());
    if let Some(root) = std::env::var_os("ORIGIN_ARTIFACT_DIR") {
        let folder = std::path::PathBuf::from(root).join("ir-boundaries");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(
            folder.join("inspection.json"),
            serde_json::to_vec_pretty(&p.inspect()).unwrap(),
        )
        .unwrap();
        std::fs::write(
            folder.join("ir.json"),
            serde_json::to_vec_pretty(lowered.document()).unwrap(),
        )
        .unwrap();
    }
}
