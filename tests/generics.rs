use origin_lang::{
    compile, edit, format::format, parse, parse_recovering, project, protocol, semantic::SymbolKind,
};
use std::collections::BTreeMap;
fn run(source: &str) -> Vec<String> {
    compile(source).unwrap().run().unwrap()
}
fn error(source: &str) -> String {
    compile(source).unwrap_err().code
}
fn files(items: &[(&str, &str)]) -> BTreeMap<String, String> {
    items
        .iter()
        .map(|(p, s)| (p.to_string(), s.to_string()))
        .collect()
}
const RESULT: &str = "enum Result<T,E>{Ok{value:T},Err{error:E}} ";

#[test]
fn generic_records_infer_arguments_and_substitute_fields_in_reads_and_updates() {
    assert_eq!(
        run(
            "record Box<T>{value:T} let a=Box(value:1); var b=a; b.value=2; print(a.value);print(b.value);print(Box::<Text>(value:\"hello\"));"
        ),
        ["1", "2", "{value: \"hello\"}"]
    );
    assert_eq!(
        error("record Box<T>{value:T} var a=Box(value:1);a.value=false;"),
        "E0203"
    );
}
#[test]
fn result_constructors_use_annotation_return_argument_and_explicit_context() {
    assert_eq!(
        run(&format!(
            "{RESULT} fn make()->Result<Int,Text>{{return Result::Ok(value:7);}} fn get(r:Result<Int,Text>)->Int{{match r{{Result::Ok{{value:n}}=>{{return n;}} Result::Err{{error:_}}=>{{return 0;}}}}}} let a:Result<Int,Text>=Result::Err(error:\"bad\"); print(get(make()));print(get(a));print(get(Result::Ok(value:8)));print(Result::<Int,Text>::Ok(value:9));"
        )),
        ["7", "0", "8", "Ok{value: 9}"]
    );
    assert_eq!(
        error(&format!("{RESULT} let a=Result::Ok(value:1);")),
        "E0242"
    );
}
#[test]
fn generic_named_functions_infer_or_accept_explicit_arguments() {
    assert_eq!(
        run(
            "fn identity<T>(x:T)->T{return x;} print(identity(3));print(identity(\"text\")); let empty:List<Int>=identity([]);print(empty);print(identity::<List<Text>>([]));"
        ),
        ["3", "text", "[]", "[]"]
    );
    assert_eq!(error("fn identity<T>(x:T)->T{return 1;}"), "E0203");
    assert_eq!(error("fn wrong<T>(x:T)->Int{return x+1;}"), "E0203");
    assert_eq!(error("fn wrong<T>(x:T){print(x);}"), "E0209");
}
#[test]
fn generic_functions_forward_rigid_parameters_without_capture() {
    assert_eq!(
        run(
            "record Box<T>{value:T} fn identity<T>(x:T)->T{return x;} fn wrap<T>(x:T)->Box<T>{return Box(value:identity(x));} fn forward<U>(x:U)->U{return identity::<U>(x);} print(wrap(4).value);print(forward(\"yes\"));"
        ),
        ["4", "yes"]
    );
    assert_eq!(
        error("fn same<T>(x:T,y:T)->T{return x;} fn wrong<A,B>(x:A,y:B)->A{return same(x,y);}"),
        "E0203"
    );
}
#[test]
fn generic_enum_pattern_payloads_keep_concrete_types_and_exhaustiveness() {
    assert_eq!(
        run(&format!(
            "{RESULT} let a=Result::<List<Int>,Text>::Ok(value:[1,2]);match a{{Result::Ok{{value:xs}}=>{{print(xs[1]);}} Result::Err{{error:e}}=>{{print(e);}}}}"
        )),
        ["2"]
    );
    assert_eq!(
        error(&format!(
            "{RESULT} let a=Result::<Int,Text>::Ok(value:1);match a{{Result::Ok{{value:n}}=>{{print(n+\"bad\");}} Result::Err{{error:_}}=>{{}}}}"
        )),
        "E0203"
    );
    assert_eq!(
        error(&format!(
            "{RESULT} let a=Result::<Int,Text>::Ok(value:1);match a{{Result::Ok{{value:_}}=>{{}}}}"
        )),
        "E0233"
    );
}
#[test]
fn nominal_arguments_are_invariant_even_for_phantom_parameters() {
    for source in [
        "record Tag<T>{} let a:Tag<Int>=Tag::<Text>();",
        "record Box<T>{value:T} let a:Box<Int>=Box(value:false);",
        "record A<T>{value:T} record B<T>{value:T} let a:A<Int>=B(value:1);",
        "record Tag<T>{} print(Tag::<Int>()==Tag::<Text>());",
    ] {
        assert_eq!(error(source), "E0203", "{source}");
    }
}
#[test]
fn empty_and_nested_constructors_receive_context_after_inference() {
    assert_eq!(
        run(
            "record Box<T>{value:T} fn first<T>(x:List<T>,y:T)->T{return y;} let a:Box<List<Int>>=Box(value:[]);print(a);print(first([],3)); let xs=[Box(value:[]),Box(value:[2])];print(xs);"
        ),
        ["{value: []}", "3", "[{value: []}, {value: [2]}]"]
    );
    assert_eq!(error("record Tag<T>{} let a=Tag();"), "E0242");
    assert_eq!(
        error("fn empty<T>()->List<T>{return [];} let a=empty();"),
        "E0242"
    );
    assert_eq!(
        run("fn empty<T>()->List<T>{return [];} let a:List<Bool>=empty();print(a);"),
        ["[]"]
    );
}
#[test]
fn recursive_generic_data_graphs_are_finite_and_structural_printability_is_precise() {
    assert_eq!(
        run(
            "record Node<T>{value:T,children:List<Node<T>>} let a=Node(value:1,children:[Node(value:2,children:[])]);print(a);"
        ),
        ["{children: [{children: [], value: 2}], value: 1}"]
    );
    assert_eq!(
        run("record Grow<T>{next:List<Grow<List<T>>>} print(Grow::<Int>(next:[]));"),
        ["{next: []}"]
    );
    assert_eq!(
        error("record Box<T>{value:T} fn unit(){} print(Box(value:unit()));"),
        "E0209"
    );
    assert_eq!(
        error(
            "record Root<T>{next:List<Bad<Unit>>} record Bad<T>{value:T} print(Root::<Int>(next:[]));"
        ),
        "E0209"
    );
    assert_eq!(run("record Tag<T>{} print(Tag::<Unit>());"), ["{}"]);
}
#[test]
fn arity_scope_and_reserved_parameter_names_have_source_diagnostics() {
    for (source, code) in [
        ("record Box<T>{x:T} let a:Box=Box(x:1);", "E0240"),
        ("record Box<T>{x:T} let a:Box<Int,Text>=Box(x:1);", "E0240"),
        ("record Box<T,T>{x:T}", "E0241"),
        ("record Box<Int>{x:Int}", "E0241"),
        ("record Box<T>{x:T<Int>}", "E0240"),
        ("fn f<T>(x:T)->T{return x;} let x:T=1;", "E0220"),
        ("fn f<T>(T:T)->T{return T;}", "E0201"),
        (
            "fn f<T>(x:T)->T{return x;} print(f::<Int,Text>(1));",
            "E0240",
        ),
        ("fn f(x:Int)->Int{return x;} print(f::<Int>(1));", "E0240"),
        ("print::<Int>(1);", "E0240"),
    ] {
        assert_eq!(error(source), code, "{source}");
    }
}
#[test]
fn generic_source_formats_recovers_and_preserves_comparison_tokens() {
    let source = "record Box<T>{value:T} fn id<T>(x:T)->T{return x;} let a:Box<List<Int>>=Box::<List<Int>>(value:[]); print(id::<Int>(1)<2);";
    let formatted = format(source).unwrap().formatted_source;
    assert!(!format(&formatted).unwrap().changed);
    assert!(formatted.contains("id::<Int>(1) < 2"));
    assert_eq!(run(source), run(&formatted));
    assert_eq!(
        parse(source).unwrap().program.records[0].type_parameters[0].text,
        "T"
    );
    let recovery = parse_recovering("record Bad<T,>{value:T} record Good<U>{value:U}").unwrap();
    assert!(!recovery.syntax_valid());
    assert_eq!(recovery.program.records[0].name.text, "Good");
}
#[test]
fn type_parameters_are_navigable_symbols_and_checked_rename_targets() {
    let source = "record Box<T>{value:T} fn wrap<T>(x:T)->Box<T>{return Box::<T>(value:x);} print(wrap(3).value);";
    let c = compile(source).unwrap();
    let parameters: Vec<_> = c
        .semantic()
        .symbols
        .iter()
        .filter(|s| s.kind == SymbolKind::TypeParameter)
        .collect();
    assert_eq!(parameters.len(), 2);
    for symbol in parameters {
        let preview = edit::rename(
            &c,
            &edit::RenameRequest {
                schema_version: protocol::RENAME_SCHEMA.into(),
                expected_source: source.into(),
                symbol_id: symbol.id.clone(),
                new_name: "Element".into(),
            },
        )
        .unwrap();
        assert_eq!(run(&preview.new_source), ["3"]);
        assert!(preview.new_source.contains("<Element>"));
    }
}
#[test]
fn generic_project_aliases_transitive_types_and_cycles_preserve_identity() {
    let sources = files(&[
        (
            "main.origin",
            "import \"api.origin\" as a; import \"types.origin\" as t; let b:t.Box<Int>=a.make(4);print(b.value);print(a.wrap(\"ok\").value);",
        ),
        (
            "api.origin",
            "import \"types.origin\" as t; fn make<T>(x:T)->t.Box<T>{return t.Box(value:x);} fn wrap<U>(x:U)->t.Box<U>{return make(x);}",
        ),
        (
            "types.origin",
            "import \"api.origin\" as a; record Box<T>{value:T}",
        ),
    ]);
    let p = project::compile_project("main.origin", &sources).unwrap();
    assert_eq!(p.run().unwrap(), ["4", "ok"]);
    let no_direct_type_import = files(&[
        (
            "main.origin",
            "import \"api.origin\" as a; print(a.make(4).value);",
        ),
        ("api.origin", &sources["api.origin"]),
        ("types.origin", &sources["types.origin"]),
    ]);
    assert_eq!(
        project::compile_project("main.origin", &no_direct_type_import)
            .unwrap()
            .run()
            .unwrap(),
        ["4"]
    );
}
#[test]
fn generated_generic_source_programs_match_independent_scalar_and_list_values() {
    for n in -30..30 {
        let source = format!(
            "record Pair<A,B>{{first:A,second:B}} fn id<T>(x:T)->T{{return x;}} let p=Pair(first:id({n}),second:[{n},{}]);print(p.first);print(p.second[1]);",
            n + 1
        );
        assert_eq!(run(&source), [n.to_string(), (n + 1).to_string()]);
    }
}

#[test]
fn exponentially_growing_instantiations_stop_with_a_bounded_diagnostic() {
    let mut source="record Pair<A,B>{left:A,right:B} fn dup<T>(x:T)->Pair<T,T>{return Pair(left:x,right:x);} let a0=1;".to_string();
    for i in 1..26 {
        source.push_str(&format!("let a{i}=dup(a{});", i - 1));
    }
    assert_eq!(error(&source), "E0243");
}
#[test]
fn repeated_contextual_empty_calls_do_not_spend_unperformed_inference_work() {
    let mut source = "fn empty<T>()->List<T>{return [];}".to_string();
    for i in 0..80 {
        source.push_str(&format!("let x{i}:List<List<Int>>=[empty()];"));
    }
    source.push_str("print(len(x79));");
    assert_eq!(run(&source), ["1"]);
}
#[test]
fn instantiated_depth_is_checked_after_substitution_not_only_at_parse_time() {
    let mut source = "fn nest<T>(x:T)->List<T>{return [x];} let a0=1;".to_string();
    for i in 1..35 {
        source.push_str(&format!("let a{i}=nest(a{});", i - 1));
    }
    assert_eq!(error(&source), "E0243");
}
#[test]
fn generic_parameter_project_rename_preserves_other_scopes_and_erased_execution() {
    let sources = files(&[
        (
            "main.origin",
            "import \"model.origin\" as m;print(m.wrap(4).value);",
        ),
        (
            "model.origin",
            "record Box<T>{value:T} fn wrap<T>(x:T)->Box<T>{return Box::<T>(value:x);}",
        ),
    ]);
    let p = project::compile_project("main.origin", &sources).unwrap();
    let target = p.modules()["model.origin"]
        .semantic()
        .symbols
        .iter()
        .rev()
        .find(|s| s.kind == SymbolKind::TypeParameter)
        .unwrap();
    let preview = project::rename(
        &p,
        &project::ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: sources,
            symbol_id: target.id.clone(),
            new_name: "Element".into(),
        },
    )
    .unwrap();
    assert!(preview.new_sources["model.origin"].contains("record Box<T>"));
    assert_eq!(
        project::compile_project("main.origin", &preview.new_sources)
            .unwrap()
            .run()
            .unwrap(),
        ["4"]
    );
}
#[test]
fn effect_queries_use_generic_declaration_calls_without_specialization_duplicates() {
    let c = compile("fn keep<T>(x:T)->T{print(1);return x;} print(keep(2));print(keep(\"x\"));")
        .unwrap();
    let report = c.effects();
    assert_eq!(report.nodes.len(), 2);
    let entry = report
        .nodes
        .iter()
        .find(|n| n.id == report.entry_node)
        .unwrap();
    assert_eq!(entry.calls.len(), 2);
    assert_eq!(entry.calls[0].target, entry.calls[1].target);
    assert_eq!(entry.transitive.len(), 1);
    assert_eq!(c.run().unwrap(), ["1", "2", "1", "x"]);
}
#[test]
fn generic_rename_requests_reject_pre_generic_protocols_and_new_name_capture() {
    let source = "record Box<T>{value:T} let b=Box(value:1);";
    let c = compile(source).unwrap();
    let target = c
        .semantic()
        .symbols
        .iter()
        .find(|s| s.kind == SymbolKind::TypeParameter)
        .unwrap();
    for (version, name) in [
        ("origin.rename/0.8", "Item"),
        (protocol::RENAME_SCHEMA, "Int"),
        (protocol::RENAME_SCHEMA, "Box"),
    ] {
        assert!(
            edit::rename(
                &c,
                &edit::RenameRequest {
                    schema_version: version.into(),
                    expected_source: source.into(),
                    symbol_id: target.id.clone(),
                    new_name: name.into()
                }
            )
            .is_err()
        );
    }
}
