use origin_lang::{
    compile,
    ir::{self, Operation, SlotKind},
    semantic::SymbolKind,
};
fn same(source: &str, expected: Result<Vec<&str>, &str>) {
    let c = compile(source).unwrap_or_else(|e| panic!("{e:?}: {source}"));
    let ir = c.lower_ir().unwrap();
    ir.validate().unwrap();
    let before = c.run_measured();
    match expected {
        Ok(output) => assert_eq!(before.result.as_ref().unwrap(), &output),
        Err(code) => assert_eq!(before.result.as_ref().unwrap_err().code, code),
    }
    let mut metrics = serde_json::to_value(before.metrics).unwrap();
    metrics.as_object_mut().unwrap().remove("elapsed_ns");
    let reference = ir.run_reference_measured_with_io(&mut origin_lang::host_io::IoHost::default());
    assert_eq!(before.result, reference.result.map_err(|e| e.diagnostic));
    let mut other = serde_json::to_value(reference.metrics).unwrap();
    other.as_object_mut().unwrap().remove("elapsed_ns");
    assert_eq!(metrics, other);
    let run = ir.run_measured_with_io(
        &mut origin_lang::host_io::IoHost::default(),
        ir::VmLimits::default(),
    );
    assert_eq!(before.result, run.result.map_err(|e| e.diagnostic));
    let mut other = serde_json::to_value(run.metrics).unwrap();
    other.as_object_mut().unwrap().remove("elapsed_ns");
    assert_eq!(metrics, other);
}
#[test]
fn snapshot_evaluation_order_unicode_and_nested_control_are_consistent() {
    same(
        "fn values()->List<Int>{print(\"once\");return [1,2,3];}var source=values();var n=0;for value in source{source=[99];n=n+value;}print(n);print(source);",
        Ok(vec!["once", "6", "[99]"]),
    );
    same(
        "for ch in \"Aবাংলা🧪é\"{print(ch);}",
        Ok(vec!["A", "ব", "া", "ং", "ল", "া", "🧪", "e", "́"]),
    );
    same(
        "var n=0;for a in [1,2,3]{for b in [1,2,3]{if b==2{continue;}if a==3{break;}n=n+a*b;}}print(n);",
        Ok(vec!["12"]),
    );
    same(
        "let empty:List<Int>=[];for item in empty{assert(false);}for ch in \"\"{assert(false);}print(1);",
        Ok(vec!["1"]),
    );
    same(
        "for item in [1,2,3]{if item==2{assert(false);}}",
        Err("E0316"),
    );
}
#[test]
fn generic_iteration_and_per_iteration_closure_snapshots_are_private() {
    same(
        "fn first<T>(items:List<T>,fallback:T)->T{for item in items{return item;}return fallback;}print(first([4,5],0));let empty:List<Text>=[];print(first(empty,\"fallback\"));",
        Ok(vec!["4", "fallback"]),
    );
    same(
        "var callbacks:List<Fn()->Int>=[];for item in [1,2,3]{let callback=fn [item]()->Int{return item;};callbacks=callbacks+[callback];}let a=callbacks[0];let b=callbacks[1];let c=callbacks[2];print(a());print(b());print(c());",
        Ok(vec!["1", "2", "3"]),
    );
    same(
        "fn first<T>(items:List<T>,fallback:T)->Fn()->T{for item in items{return fn [item]()->T{return item;};}return fn [fallback]()->T{return fallback;};}let f=first([7],0);let empty:List<Text>=[];let g=first(empty,\"fallback\");print(f());print(g());",
        Ok(vec!["7", "fallback"]),
    );
}
#[test]
fn iteration_bindings_are_immutable_scoped_and_not_assumed_nonempty() {
    for (source, code) in [
        ("for x in 3{}", "E0297"),
        ("for x in true{}", "E0297"),
        ("let x=[1];for x in x{}", "E0201"),
        ("for x in [1]{x=2;}", "E0210"),
        ("for x in [1]{}print(x);", "E0206"),
        ("fn f(xs:List<Int>)->Int{for x in xs{return x;}}", "E0202"),
    ] {
        assert_eq!(compile(source).unwrap_err().code, code, "{source}");
    }
    same(
        "let x=[1,2];for item in x{{let another=8;print(another);}print(item);}print(x);",
        Ok(vec!["8", "1", "8", "2", "[1, 2]"]),
    );
}
#[test]
fn for_metadata_resolves_binding_slots_types_captures_and_cleanup() {
    let source = "for item in [1,2]{let f=fn [item]()->Int{return item;};print(f());}";
    let c = compile(source).unwrap();
    let symbol = c
        .semantic()
        .symbols
        .iter()
        .find(|s| s.kind == SymbolKind::LoopBinding)
        .unwrap();
    assert!(!symbol.mutable);
    assert_eq!(symbol.name, "item");
    assert!(
        c.semantic()
            .references
            .iter()
            .any(|r| r.symbol_id == symbol.id)
    );
    let lowered = c.lower_ir().unwrap();
    let d = lowered.document();
    let (for_id, slot, body) = d
        .nodes
        .iter()
        .enumerate()
        .find_map(|(i, n)| {
            if let Operation::For { slot, body, .. } = n.operation {
                Some((i, slot, body))
            } else {
                None
            }
        })
        .unwrap();
    assert_eq!(
        d.functions[d.nodes[for_id].owner.0 as usize].slots[slot.0 as usize].kind,
        SlotKind::Iteration
    );
    let mut bad = d.clone();
    if let Operation::Block { locals, .. } = &mut bad.nodes[body.0 as usize].operation {
        locals.retain(|s| *s != slot);
    }
    assert!(ir::validate_document(&bad).is_err());
    let mut bad = d.clone();
    bad.functions[d.nodes[for_id].owner.0 as usize].slots[slot.0 as usize].mutable = true;
    assert!(ir::validate_document(&bad).is_err());
}
#[test]
fn finite_iteration_still_enforces_fuel_at_binding_source_sites() {
    let source = "// 🧪 বাংলা\nfor item in range(0,20000){}";
    same(source, Err("E0300"));
    let c = compile(source).unwrap();
    let error = c.run().unwrap_err();
    assert_eq!(&source[error.span.start..error.span.end], "item");
}
#[test]
fn formatting_recovery_effects_and_checked_rename_follow_loop_identity() {
    use origin_lang::{
        edit::{RenameRequest, rename},
        protocol,
    };
    let source = "// বাংলা 🧪\r\nfn noisy()->Unit{print(7);}for callback in [fn noisy]{callback();}for item in [1,2]{let f=fn [item]()->Int{return item;};print(f());}";
    let c = compile(source).unwrap();
    let effects = c.effects();
    let value = serde_json::to_value(effects).unwrap();
    assert_eq!(value["function_value_targets"].as_array().unwrap().len(), 2);
    assert!(value["nodes"].as_array().unwrap().iter().any(|n| {
        n["indirect_calls"]
            .as_array()
            .is_some_and(|calls| !calls.is_empty())
    }));
    let loop_symbol = c
        .semantic()
        .symbols
        .iter()
        .find(|s| s.kind == SymbolKind::LoopBinding && s.name == "item")
        .unwrap();
    let request = |name: &str| RenameRequest {
        schema_version: protocol::RENAME_SCHEMA.into(),
        expected_source: source.into(),
        symbol_id: loop_symbol.id.clone(),
        new_name: name.into(),
    };
    let preview = rename(&c, &request("element")).unwrap();
    assert_eq!(
        compile(&preview.new_source).unwrap().run().unwrap(),
        ["7", "1", "2"]
    );
    assert_eq!(preview.edits.len(), 3);
    for reserved in ["for", "in"] {
        assert_eq!(rename(&c, &request(reserved)).unwrap_err().code, "E0404");
    }
    assert_eq!(rename(&c, &request("f")).unwrap_err().code, "E0405");
    let formatted = origin_lang::format::format(source).unwrap();
    assert_eq!(compile(&formatted.formatted_source).unwrap().run(), c.run());
    assert!(
        !origin_lang::format::format(&formatted.formatted_source)
            .unwrap()
            .changed
    );
    let recovered = origin_lang::parse_recovering("for in [1]{} let good=1;").unwrap();
    assert!(!recovered.syntax_valid());
    assert!(recovered.program.statements.iter().any(
        |s| matches!(&s.kind,origin_lang::syntax::StmtKind::Binding{name,..} if name.text=="good")
    ));
}
