use origin_lang::{
    compile, edit,
    effects::{Effect, NodeKind},
    format::format,
    project, protocol,
    semantic::SymbolKind,
};
use std::collections::BTreeMap;
fn run(source: &str) -> Vec<String> {
    compile(source).unwrap().run().unwrap()
}
fn error(source: &str) -> String {
    compile(source).unwrap_err().code
}
fn checked(source: &str) -> project::ProjectCompilation {
    project::compile_project(
        "main.origin",
        &BTreeMap::from([("main.origin".into(), source.into())]),
    )
    .unwrap()
}

#[test]
fn explicit_capture_takes_a_snapshot_and_each_invocation_has_its_own_values() {
    assert_eq!(
        run(
            "var offset=3;let add=fn [offset](value:Int)->Int{return value+offset;};offset=9;print(add(2));print(add(2));print(offset);"
        ),
        ["5", "5", "9"]
    );
}
#[test]
fn copied_aggregate_captures_do_not_alias_outer_data_or_previous_invocations() {
    assert_eq!(
        run(
            "var data=[1,2];let change=fn [data](n:Int)->List<Int>{var local=data;local[0]=n;return local;};data[1]=9;print(change(4));print(change(5));print(data);"
        ),
        ["[4, 2]", "[5, 2]", "[1, 9]"]
    );
}
#[test]
fn capturing_closures_return_from_functions_and_work_as_generic_callbacks() {
    let source = "import \"std:list\" as list;fn make(offset:Int)->Fn(Int)->Int{return fn [offset](value:Int)->Int{return value+offset;};}let add=make(4);print(list.map([1,2,3],add));print(list.map([1,2],fn [](value:Int)->Text{return to_text(value);}));";
    assert_eq!(
        checked(source).run().unwrap(),
        ["[5, 6, 7]", "[\"1\", \"2\"]"]
    );
}
#[test]
fn generic_factory_closures_keep_enclosing_rigid_parameter_identity() {
    assert_eq!(
        run(
            "fn constant<T>(value:T)->Fn()->T{return fn [value]()->T{return value;};}let number=constant(7);let text=constant(\"okay\");print(number());print(text());"
        ),
        ["7", "okay"]
    );
}
#[test]
fn nested_closures_snapshot_parameters_and_captured_values() {
    assert_eq!(
        run(
            "let base=2;let make=fn [base](offset:Int)->Fn(Int)->Int{return fn [base,offset](value:Int)->Int{return value+base+offset;};};let a=make(3);let b=make(9);print(a(1));print(b(1));"
        ),
        ["6", "12"]
    );
}
#[test]
fn captures_can_contain_named_function_values_and_other_closures() {
    assert_eq!(
        run(
            "fn twice(n:Int)->Int{return n*2;}let first=fn twice;let wrapped=fn [first](n:Int)->Int{return first(n)+1;};let copied=wrapped;let outer=fn [copied](n:Int)->Int{return copied(n)+1;};print(outer(3));"
        ),
        ["8"]
    );
}
#[test]
fn missing_duplicate_and_uncaptured_bindings_are_rejected() {
    assert_eq!(
        error("let op=fn [missing]()->Int{return missing;};"),
        "E0292"
    );
    assert_eq!(
        error("let value=1;let op=fn [value,value]()->Int{return value;};"),
        "E0292"
    );
    assert_eq!(
        error("let value=1;let op=fn []()->Int{return value;};"),
        "E0206"
    );
    assert_eq!(
        error("let value=1;let op=fn [value](value:Int)->Int{return value;};"),
        "E0201"
    );
}
#[test]
fn captured_bindings_and_their_fields_cannot_be_assigned() {
    assert_eq!(error("var value=1;let op=fn [value](){value=2;};"), "E0293");
    assert_eq!(
        error("var values=[1];let op=fn [values](){values[0]=2;};"),
        "E0293"
    );
    assert_eq!(
        error("record Row{value:Int}var row=Row(value:1);let op=fn [row](){row.value=2;};"),
        "E0293"
    );
}
#[test]
fn closures_have_separate_return_loop_and_propagation_boundaries() {
    assert_eq!(error("while true{let op=fn [](){break;};break;}"), "E0211");
    assert_eq!(
        error("let op=fn [](n:Int)->Int{if n>0{return n;}};"),
        "E0202"
    );
    let source = "import \"std:result\" as r;fn task()->r.Result<Int,Text>{let op=fn []()->r.Result<Int,Text>{let value:r.Result<Int,Text>=r.Result::Err(error:\"stop\");let number=value?;return r.Result::Ok(value:number);};return op();}print(task());";
    assert_eq!(checked(source).run().unwrap(), ["Err{error: \"stop\"}"]);
    let bad = "import \"std:result\" as r;fn task()->r.Result<Int,Text>{let op=fn [](){let value:r.Result<Int,Text>=r.Result::Err(error:\"bad\");value?;};return r.Result::Ok(value:1);}";
    assert_eq!(
        project::compile_project(
            "main.origin",
            &BTreeMap::from([("main.origin".into(), bad.into())])
        )
        .unwrap_err()
        .diagnostic
        .code,
        "E0250"
    );
}
#[test]
fn closure_signatures_and_captures_cannot_hide_resource_borrows() {
    for source in [
        "import \"std:fs\" as fs;let op=fn [](file:fs.ReadFile)->Int{return 1;};",
        "import \"std:fs\" as fs;fn borrow(file:fs.ReadFile){let op=fn [file]()->Int{return 1;};}",
    ] {
        assert_eq!(
            project::compile_project(
                "main.origin",
                &BTreeMap::from([("main.origin".into(), source.into())])
            )
            .unwrap_err()
            .diagnostic
            .code,
            "E0271"
        );
    }
}
#[test]
fn a_closure_cannot_acquire_entry_only_authority() {
    let source = "import \"std:fs\" as fs;import \"std:io\" as io;import \"std:result\" as r;let op=fn []()->r.Result<fs.ReadDir,io.Error>{return fs.read_root();};";
    assert_eq!(
        project::compile_project(
            "main.origin",
            &BTreeMap::from([("main.origin".into(), source.into())])
        )
        .unwrap_err()
        .diagnostic
        .code,
        "E0261"
    );
}
#[test]
fn closure_metadata_retains_capture_ids_modes_owners_and_typed_reads() {
    let unit = compile(
        "var offset=3;let add=fn [offset](value:Int)->Int{return value+offset;};print(add(2));",
    )
    .unwrap();
    let model = unit.semantic();
    let descriptor = &model.closures[0];
    let source = model.symbols.iter().find(|s| s.name == "offset").unwrap();
    assert_eq!(descriptor.captures[0].symbol_id, source.id);
    assert_eq!(descriptor.captures[0].mode, "copy_immutable");
    assert!(
        model
            .symbols
            .iter()
            .any(|s| s.kind == SymbolKind::Closure && s.id == descriptor.symbol_id)
    );
    assert!(model.references.iter().any(|r| r.role == "capture_read"
        && r.owner == descriptor.symbol_id
        && r.symbol_id == source.id));
    assert_eq!(descriptor.creator, "module");
}
#[test]
fn closure_effects_are_separate_until_an_indirect_call_reaches_the_union() {
    assert!(run("fn [](){print(9);};").is_empty());
    let unit = compile("let unused=fn [](){print(9);};").unwrap();
    let report = unit.effects();
    assert!(
        report
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::Script)
            .unwrap()
            .transitive
            .is_empty()
    );
    assert_eq!(
        report
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::Closure)
            .unwrap()
            .direct,
        [Effect::BufferedOutput]
    );
    let unit = compile("let op=fn [](){print(9);};op();").unwrap();
    assert_eq!(unit.run().unwrap(), ["9"]);
    assert!(
        unit.effects()
            .nodes
            .iter()
            .find(|n| n.kind == NodeKind::Script)
            .unwrap()
            .transitive
            .contains(&Effect::BufferedOutput)
    );
}
#[test]
fn captured_symbol_rename_changes_capture_tokens_and_all_body_reads() {
    let unit = compile(
        "var offset=3;let add=fn [offset](value:Int)->Int{return value+offset;};print(add(2));",
    )
    .unwrap();
    let target = unit
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "offset")
        .unwrap();
    let request = edit::RenameRequest {
        schema_version: protocol::RENAME_SCHEMA.into(),
        expected_source: unit.source().into(),
        symbol_id: target.id.clone(),
        new_name: "amount".into(),
    };
    let preview = edit::rename(&unit, &request).unwrap();
    assert_eq!(preview.edits.len(), 3);
    assert_eq!(run(&preview.new_source), ["5"]);
    let closure = unit
        .semantic()
        .symbols
        .iter()
        .find(|s| s.kind == SymbolKind::Closure)
        .unwrap();
    assert_eq!(
        edit::rename(
            &unit,
            &edit::RenameRequest {
                symbol_id: closure.id.clone(),
                ..request
            }
        )
        .unwrap_err()
        .code,
        "E0403"
    );
}
#[test]
fn formatter_and_recovery_preserve_explicit_capture_syntax() {
    let source =
        "let offset=2;let add=fn [offset](value:Int)->Int{return value+offset;};print(add(3));";
    let formatted = format(source).unwrap();
    assert_eq!(run(&formatted.formatted_source), ["5"]);
    assert!(
        origin_lang::parse_recovering(&(source.to_owned() + "let broken=;"))
            .unwrap()
            .program
            .statements
            .len()
            >= 3
    );
}

#[test]
fn closure_capture_weight_depth_and_syntax_counts_are_bounded() {
    let source = "var op:Fn()->Int=fn []()->Int{return 0;};var index=0;while index<70{let previous=op;op=fn [previous]()->Int{return previous();};index=index+1;}";
    assert_eq!(compile(source).unwrap().run().unwrap_err().code, "E0317");
    let source = "var text=\"x\";var index=0;while index<18{text=text+text;index=index+1;}let values=[text,text,text,text,text,text,text,text];let second=values;let op=fn [values,second](){};";
    assert_eq!(compile(source).unwrap().run().unwrap_err().code, "E0312");
    let names = (0..33)
        .map(|i| format!("v{i}"))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(
        origin_lang::parse(&format!("let op=fn [{names}](){{}};"))
            .unwrap_err()
            .code,
        "E0294"
    );
    let source = format!("{}{}", "let op=fn [](){".repeat(20), "};".repeat(20));
    assert_eq!(error(&source), "E0294");
}

#[test]
fn recursive_closure_calls_stop_before_exhausting_the_host_stack() {
    let source = "fn recur(n:Int)->Int{let again=fn [](value:Int)->Int{return recur(value);};return again(n);}print(recur(1));";
    assert_eq!(compile(source).unwrap().run().unwrap_err().code, "E0301");
}

#[test]
fn repeated_creation_at_one_source_site_has_distinct_snapshot_environments() {
    let source = "var callbacks:List<Fn()->Int>=[];var index=0;while index<3{callbacks=push(callbacks,fn [index]()->Int{return index;});index=index+1;}let first=callbacks[0];let last=callbacks[2];print(first());print(last());";
    assert_eq!(run(source), ["0", "2"]);
}

#[test]
fn generic_type_parameter_rename_preserves_nested_capture_contracts() {
    let unit=compile("fn constant<T>(value:T)->Fn()->T{return fn [value]()->T{return value;};}let op=constant(7);print(op());").unwrap();
    let target = unit
        .semantic()
        .symbols
        .iter()
        .find(|s| s.kind == SymbolKind::TypeParameter)
        .unwrap();
    let preview = edit::rename(
        &unit,
        &edit::RenameRequest {
            schema_version: protocol::RENAME_SCHEMA.into(),
            expected_source: unit.source().into(),
            symbol_id: target.id.clone(),
            new_name: "Element".into(),
        },
    )
    .unwrap();
    assert_eq!(run(&preview.new_source), ["7"]);
}

#[test]
fn normative_closure_example_is_executable() {
    let document = include_str!("../docs/CLOSURES.md");
    let source = document
        .split("```origin\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    assert_eq!(run(source), ["5", "5"]);
}

#[test]
fn argument_propagation_stays_in_the_creator_before_the_closure_call() {
    let source = "import \"std:result\" as r;fn fail()->r.Result<Int,Text>{return r.Result::Err(error:\"stop\");}fn task()->r.Result<Int,Text>{let operation=fn [](value:Int)->Int{print(99);return value;};let number=operation(fail()?);return r.Result::Ok(value:number);}print(task());";
    assert_eq!(checked(source).run().unwrap(), ["Err{error: \"stop\"}"]);
}
