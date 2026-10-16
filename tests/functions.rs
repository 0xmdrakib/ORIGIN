use origin_lang::{compile, effects::Effect, format::format, project};
use std::collections::BTreeMap;

fn run(source: &str) -> Vec<String> {
    compile(source).unwrap().run().unwrap()
}
fn error(source: &str) -> String {
    compile(source).unwrap_err().code
}
fn project(source: &str) -> origin_lang::project::ProjectCompilation {
    project::compile_project(
        "main.origin",
        &BTreeMap::from([("main.origin".into(), source.into())]),
    )
    .unwrap()
}

#[test]
fn named_function_values_are_typed_copied_and_called() {
    assert_eq!(
        run(
            "fn square(x:Int)->Int{return x*x;} fn apply(op:Fn(Int)->Int,x:Int)->Int{return op(x);} let operation=fn square;print(operation(6));print(apply(operation,7));"
        ),
        ["36", "49"]
    );
}
#[test]
fn generic_function_references_instantiate_explicitly_or_from_context() {
    assert_eq!(
        run(
            "fn identity<T>(x:T)->T{return x;} let first=fn identity::<Int>;let second:Fn(Text)->Text=fn identity;print(first(8));print(second(\"okay\"));"
        ),
        ["8", "okay"]
    );
    assert_eq!(
        error("fn identity<T>(x:T)->T{return x;} let op=fn identity;"),
        "E0242"
    );
}
#[test]
fn higher_order_generic_bodies_substitute_callable_parameters_and_results() {
    assert_eq!(
        run(
            "fn identity<T>(x:T)->T{return x;} fn apply<T,U>(op:Fn(T)->U,x:T)->U{return op(x);} print(apply(fn identity::<Int>,3));print(apply(fn identity::<Text>,\"yes\"));"
        ),
        ["3", "yes"]
    );
}
#[test]
fn functions_can_be_returned_stored_and_reassigned_without_captures() {
    assert_eq!(
        run(
            "record Action{op:Fn(Int)->Int} fn up(x:Int)->Int{return x+1;} fn down(x:Int)->Int{return x-1;} fn choose(flag:Bool)->Fn(Int)->Int{if flag{return fn up;}return fn down;} let item=Action(op:choose(true));var op=item.op;print(op(4));op=choose(false);print(op(4));let ops=[fn up,fn down];let selected=ops[1];print(selected(9));"
        ),
        ["5", "3", "8"]
    );
}
#[test]
fn callable_mismatches_arity_and_noncallable_values_are_rejected() {
    assert_eq!(
        error("fn f(x:Int)->Int{return x;}let op:Fn(Text)->Int=fn f;"),
        "E0203"
    );
    assert_eq!(
        error("fn f(x:Int)->Int{return x;}let op=fn f;op(false);"),
        "E0203"
    );
    assert_eq!(
        error("fn f(x:Int)->Int{return x;}let op=fn f;op();"),
        "E0208"
    );
    assert_eq!(error("let op=3;op(1);"), "E0291");
    assert_eq!(
        error("fn f(x:Int)->Int{return x;}let op=fn f;op::<Int>(1);"),
        "E0240"
    );
}
#[test]
fn function_values_and_containers_are_not_printable_or_equatable() {
    for operation in ["print(op);", "print([op]);", "print(op==op);"] {
        assert!(compile(&format!("fn f()->Int{{return 1;}}let op=fn f;{operation}")).is_err());
    }
}
#[test]
fn references_require_source_functions_and_do_not_capture_script_locals() {
    assert_eq!(error("let op=fn print;"), "E0290");
    assert_eq!(error("record Box{value:Int}let op=fn Box;"), "E0290");
    assert_eq!(
        error("let value=3;fn f()->Int{return value;}let op=fn f;"),
        "E0206"
    );
}
#[test]
fn function_type_depth_and_arity_are_bounded() {
    let ty = format!("{}Int", "Fn() -> ".repeat(35));
    assert!(origin_lang::parse(&format!("let op:{ty}=0;")).is_err());
    let parameters = vec!["Int"; 33].join(",");
    assert!(origin_lang::parse(&format!("let op:Fn({parameters})->Int=0;")).is_err());
}
#[test]
fn bundled_list_helpers_preserve_order_and_empty_identity() {
    let source = "import \"std:list\" as list;fn square(n:Int)->Int{return n*n;}fn even(n:Int)->Bool{return n%2==0;}fn sum(a:Int,b:Int)->Int{return a+b;}let transformed=list.map([1,2,3,4],fn square);print(transformed);print(list.filter(transformed,fn even));print(list.fold(transformed,0,fn sum));let empty:List<Int>=[];print(list.map(empty,fn square));print(list.fold(empty,7,fn sum));";
    assert_eq!(
        project(source).run().unwrap(),
        ["[1, 4, 9, 16]", "[4, 16]", "30", "[]", "7"]
    );
}
#[test]
fn imported_references_resolve_and_callback_locals_are_not_qualified() {
    let sources=BTreeMap::from([("main.origin".into(),"import \"math.origin\" as math;fn apply(op:Fn(Int)->Int)->Int{return op(3);}print(apply(fn math.square));".into()),("math.origin".into(),"fn square(n:Int)->Int{return n*n;}".into())]);
    let checked = project::compile_project("main.origin", &sources).unwrap();
    assert_eq!(checked.run().unwrap(), ["9"]);
    assert!(
        checked.modules()["main.origin"]
            .semantic()
            .references
            .iter()
            .any(|r| r.role == "function_value" && r.symbol_id.starts_with("math.origin#s"))
    );
}
#[test]
fn indirect_effects_include_all_address_taken_functions_and_are_visible() {
    let checked=compile("fn quiet(n:Int)->Int{return n;}fn noisy(n:Int)->Int{print(n);return n;}fn apply(op:Fn(Int)->Int)->Int{return op(2);}let unused=fn noisy;print(apply(fn quiet));").unwrap();
    let report = checked.effects();
    assert_eq!(report.function_value_targets.len(), 2);
    let apply = report.nodes.iter().find(|n| n.name == "apply").unwrap();
    assert_eq!(apply.indirect_calls.len(), 1);
    assert!(apply.transitive.contains(&Effect::BufferedOutput));
    assert!(
        report
            .nodes
            .iter()
            .find(|n| n.name == "noisy")
            .unwrap()
            .entry_reachable
    );
    assert_eq!(checked.run().unwrap(), ["2"]);
}
#[test]
fn taking_a_reference_alone_does_not_execute_or_propagate_its_effects() {
    let checked = compile("fn noisy()->Int{print(1);return 1;}let unused=fn noisy;").unwrap();
    assert!(checked.run().unwrap().is_empty());
    let report = checked.effects();
    assert!(
        report
            .nodes
            .iter()
            .find(|n| n.kind == origin_lang::effects::NodeKind::Script)
            .unwrap()
            .transitive
            .is_empty()
    );
}
#[test]
fn authority_bootstrap_finalizers_and_resource_borrows_cannot_be_function_values() {
    for source in [
        "import \"std:fs\" as fs;let op=fn fs.read_root;",
        "import \"std:fs\" as fs;let op=fn fs.finish;",
    ] {
        assert_eq!(
            project::compile_project(
                "main.origin",
                &BTreeMap::from([("main.origin".into(), source.into())])
            )
            .unwrap_err()
            .diagnostic
            .code,
            "E0290"
        );
    }
    for source in [
        "import \"std:fs\" as fs;let op=fn fs.read_line;",
        "import \"std:fs\" as fs;fn borrow(file:fs.ReadFile)->Int{return 1;}let op=fn borrow;",
        "import \"std:fs\" as fs;fn borrow(op:Fn(fs.ReadFile)->Int)->Int{return 1;}",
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
fn formatter_round_trips_callback_syntax_and_semantic_roles() {
    let source = "fn f(x:Int)->Int{return x;}let op:Fn(Int)->Int=fn f;print(op(3));";
    let preview = format(source).unwrap();
    assert_eq!(run(&preview.formatted_source), ["3"]);
    let checked = compile(&preview.formatted_source).unwrap();
    assert!(
        checked
            .semantic()
            .references
            .iter()
            .any(|r| r.role == "function_value")
    );
    assert!(
        checked
            .semantic()
            .references
            .iter()
            .any(|r| r.role == "indirect_call")
    );
}

#[test]
fn deep_callback_arguments_and_runtime_recursion_report_limits() {
    let source = format!(
        "fn id(x:Int)->Int{{return x;}}let op=fn id;let value={}1{};",
        "op(".repeat(120),
        ")".repeat(120)
    );
    assert_eq!(error(&source), "E0244");
    let checked =
        compile("fn recur(n:Int)->Int{let again=fn recur;return again(n);}print(recur(1));")
            .unwrap();
    assert_eq!(checked.run().unwrap_err().code, "E0301");
}

#[test]
fn callback_arguments_execute_left_to_right_and_propagation_owns_its_boundary() {
    assert_eq!(
        run(
            "fn visit(n:Int)->Int{print(n);return n;}fn add(a:Int,b:Int)->Int{return a+b;}let op=fn add;print(op(visit(1),visit(2)));"
        ),
        ["1", "2", "3"]
    );
    let source = "import \"std:result\" as r;fn fail()->r.Result<Int,Text>{return r.Result::Err(error:\"stop\");}fn apply(op:Fn()->r.Result<Int,Text>)->r.Result<Int,Text>{let value=op()?;print(99);return r.Result::Ok(value:value);}print(apply(fn fail));";
    assert_eq!(project(source).run().unwrap(), ["Err{error: \"stop\"}"]);
}

#[test]
fn many_indirect_callers_share_one_conservative_target_union() {
    let mut source = String::new();
    for i in 0..180 {
        source.push_str(&format!(
            "fn f{i}(x:Int)->Int{{return x;}}fn a{i}(op:Fn(Int)->Int)->Int{{return op({i});}}"
        ));
    }
    source.push_str("fn noisy(x:Int)->Int{print(x);return x;}let unused=fn noisy;");
    for i in 0..180 {
        source.push_str(&format!("let v{i}=fn f{i};"));
    }
    source.push_str("print(a0(v0));");
    let checked = compile(&source).unwrap();
    let report = checked.effects();
    assert_eq!(report.function_value_targets.len(), 181);
    assert_eq!(
        report
            .nodes
            .iter()
            .map(|n| n.indirect_calls.len())
            .sum::<usize>(),
        180
    );
    assert!(
        report
            .nodes
            .iter()
            .filter(|n| n.name.starts_with('a'))
            .all(|n| n.transitive.contains(&Effect::BufferedOutput))
    );
    assert_eq!(checked.run().unwrap(), ["0"]);
}

#[test]
fn normative_function_value_example_is_executable() {
    let document = include_str!("../docs/FUNCTION_VALUES.md");
    let source = document
        .split("```origin\n")
        .nth(1)
        .unwrap()
        .split("```")
        .next()
        .unwrap();
    assert_eq!(run(source), ["36", "49"]);
}

#[test]
fn list_map_preserves_result_values_without_implicit_propagation() {
    let source = "import \"std:list\" as list;import \"std:result\" as r;fn fail(n:Int)->r.Result<Int,Text>{print(n);return r.Result::Err(error:\"bad\");}print(list.map([1,2],fn fail));";
    assert_eq!(
        project(source).run().unwrap(),
        ["1", "2", "[Err{error: \"bad\"}, Err{error: \"bad\"}]"]
    );
}
