use origin_lang::{
    compile,
    effects::{Dispatch, Effect},
    project,
    syntax::Type,
};
use std::collections::BTreeMap;
const REFERENCE: &str = include_str!("../experiments/collections/reference.origin");
fn checked(source: &str) -> project::ProjectCompilation {
    project::compile_project(
        "main.origin",
        &BTreeMap::from([
            ("main.origin".into(), source.into()),
            ("reference.origin".into(), REFERENCE.into()),
        ]),
    )
    .unwrap()
}
fn measured(
    kind: &str,
    n: usize,
) -> origin_lang::execution::MeasuredRun<project::ProjectDiagnostic> {
    checked(&format!("import \"{kind}\" as list;fn inc(value:Int)->Int{{return value+1;}}let values=list.map(range(0,{n}),fn inc);print(len(values));")).run_measured()
}

#[test]
fn native_and_reference_helpers_match_values_order_and_empty_identities() {
    for module in ["std:list", "reference.origin"] {
        let source = format!(
            "import \"{module}\" as list;let amount=3;let values=list.map([1,2,3],fn [amount](n:Int)->Int{{print(n);return n+amount;}});print(values);print(list.filter(values,fn [](n:Int)->Bool{{return n%2==0;}}));print(list.fold(values,10,fn [](a:Int,b:Int)->Int{{return a+b;}}));let empty:List<Int>=[];print(list.map(empty,fn [](n:Int)->Int{{print(99);return n;}}));print(list.fold(empty,7,fn [](a:Int,b:Int)->Int{{print(99);return a+b;}}));"
        );
        assert_eq!(
            checked(&source).run().unwrap(),
            ["1", "2", "3", "[4, 5, 6]", "[4, 6]", "25", "[]", "7"]
        );
    }
}
#[test]
fn native_map_can_change_types_return_callables_and_preserve_results() {
    let source = "import \"std:list\" as list;import \"std:result\" as r;let values=list.map([1,2],fn [](n:Int)->Fn()->Int{return fn [n]()->Int{return n;};});let first=values[0];let last=values[1];print(first());print(last());print(list.map([1,2],fn [](n:Int)->r.Result<Int,Text>{return r.Result::Err(error:to_text(n));}));";
    assert_eq!(
        checked(source).run().unwrap(),
        ["1", "2", "[Err{error: \"1\"}, Err{error: \"2\"}]"]
    );
}
#[test]
fn native_filter_and_fold_do_not_alias_caller_aggregates() {
    let source = "import \"std:list\" as list;let source=[[1],[2]];let kept=list.filter(source,fn [](row:List<Int>)->Bool{var local=row;local[0]=9;return true;});print(source);print(kept);let initial=[0];let result=list.fold([1,2],initial,fn [](state:List<Int>,n:Int)->List<Int>{var local=state;local[0]=local[0]+n;return local;});print(initial);print(result);";
    assert_eq!(
        checked(source).run().unwrap(),
        ["[[1], [2]]", "[[1], [2]]", "[0]", "[3]"]
    );
}
#[test]
fn native_callbacks_have_source_contracts_typed_dispatch_and_host_effects() {
    let unit = checked(
        "import \"std:list\" as list;fn show(n:Int)->Int{print(n);return n;}print(list.map([1,2],fn show));",
    );
    let std = unit.modules()["std:list"].semantic();
    let native = std
        .symbols
        .iter()
        .find(|s| s.name == "_origin_list_map")
        .unwrap()
        .builtin
        .as_ref()
        .unwrap();
    assert_eq!(native.callbacks, [1]);
    assert!(std.references.iter().any(|r| r.role == "callback"));
    let report = unit.effects();
    let map = report
        .nodes
        .iter()
        .find(|n| n.path == "std:list" && n.name == "map")
        .unwrap();
    assert_eq!(map.indirect_calls[0].dispatch, Dispatch::NativeCallback);
    assert!(map.transitive.contains(&Effect::BufferedOutput));
    assert_eq!(unit.run().unwrap(), ["1", "2", "[1, 2]"]);
}
#[test]
fn native_helpers_keep_exact_callable_input_result_and_accumulator_types() {
    for source in [
        "import \"std:list\" as list;list.map([1],fn [](n:Text)->Int{return 1;});",
        "import \"std:list\" as list;list.filter([1],fn [](n:Int)->Int{return n;});",
        "import \"std:list\" as list;list.fold([1],0,fn [](a:Int,b:Int)->Text{return \"wrong\";});",
    ] {
        assert!(
            project::compile_project(
                "main.origin",
                &BTreeMap::from([("main.origin".into(), source.into())])
            )
            .is_err()
        );
    }
}
#[test]
fn native_entry_points_are_private_and_reserved() {
    assert_eq!(
        compile("let value=_origin_list_map([1],fn [](n:Int)->Int{return n;});")
            .unwrap_err()
            .code,
        "E0207"
    );
    assert_eq!(
        compile("fn _origin_list_map(){}").unwrap_err().code,
        "E0201"
    );
}
#[test]
fn measurements_count_executed_bodies_and_native_callback_attempts() {
    let unit = checked(
        "import \"std:list\" as list;print(list.map([1,2,3],fn [](n:Int)->Int{return n+1;}));",
    );
    let measured = unit.run_measured();
    assert_eq!(measured.result.unwrap(), ["[2, 3, 4]"]);
    assert_eq!(measured.metrics.native_callbacks, 3);
    assert_eq!(measured.metrics.closure_calls, 3);
    assert_eq!(measured.metrics.named_calls, 1);
    assert!(measured.metrics.steps > 0 && measured.metrics.steps <= 10000);
    assert!(measured.metrics.value_work > 0 && measured.metrics.value_work <= 64 * 1024 * 1024);
    assert!(measured.metrics.peak_depth > 0 && measured.metrics.peak_depth <= 96);
}
#[test]
fn fixed_size_native_map_value_work_grows_linearly_against_reference_copying() {
    let mut native = Vec::new();
    let mut reference = Vec::new();
    for n in [16, 32, 64, 128] {
        let a = measured("std:list", n);
        let b = measured("reference.origin", n);
        assert_eq!(a.result.unwrap(), [n.to_string()]);
        assert_eq!(b.result.unwrap(), [n.to_string()]);
        assert_eq!(a.metrics.native_callbacks, n);
        assert_eq!(b.metrics.native_callbacks, 0);
        native.push(a.metrics.value_work);
        reference.push(b.metrics.value_work);
    }
    for pair in native.windows(2) {
        assert!(pair[1] <= pair[0] * 2);
    }
    assert!(reference[3] > reference[0] * 20);
    assert!(reference[3] > native[3] * 5);
}
#[test]
fn callback_traps_stop_before_later_elements_and_retain_failure_metrics() {
    let source = "import \"std:list\" as list;fn bad(n:Int)->Int{return n/(n-2);}print(list.map([0,1,2,3],fn bad));";
    let measured = checked(source).run_measured();
    assert_eq!(measured.result.unwrap_err().diagnostic.code, "E0304");
    assert_eq!(measured.metrics.native_callbacks, 3);
    assert_eq!(measured.metrics.named_calls, 4);
}
#[test]
fn native_output_weight_is_checked_before_building_all_callback_results() {
    let source = "import \"std:list\" as list;var text=\"x\";var index=0;while index<18{text=text+text;index=index+1;}list.map(range(0,20),fn [text](n:Int)->Text{return text;});";
    let measured = checked(source).run_measured();
    assert_eq!(measured.result.unwrap_err().diagnostic.code, "E0312");
    assert!(measured.metrics.native_callbacks < 20);
}
#[test]
fn native_output_depth_is_checked_at_each_append() {
    let source = "import \"std:list\" as list;record Node{next:List<Node>}fn make(n:Int)->Node{var node=Node(next:[]);var index=0;while index<31{node=Node(next:[node]);index=index+1;}return node;}list.map([1,2],fn make);";
    let measured = checked(source).run_measured();
    assert_eq!(measured.result.unwrap_err().diagnostic.code, "E0317");
    assert_eq!(measured.metrics.native_callbacks, 1);
}
#[test]
fn native_iterations_cannot_bypass_fuel_even_with_empty_callback_bodies() {
    let measured = checked("import \"std:list\" as list;list.map(range(0,20000),fn [](n:Int){});")
        .run_measured();
    assert_eq!(measured.result.unwrap_err().diagnostic.code, "E0300");
    assert_eq!(measured.metrics.steps, 10000);
    assert!(measured.metrics.native_callbacks < 10000);
}
#[test]
fn standalone_measurements_preserve_failures_and_do_not_execute_unused_functions() {
    let unit = compile("fn unused(){print(99);}print(1);print(1/0);").unwrap();
    let measured = unit.run_measured();
    assert_eq!(measured.result.unwrap_err().code, "E0304");
    assert_eq!(measured.metrics.named_calls, 0);
    assert!(measured.metrics.steps > 0);
}
#[test]
fn generic_native_wrapper_result_types_remain_source_derived() {
    let unit = checked(
        "import \"std:list\" as list;let values=list.map([1,2],fn [](n:Int)->Text{return to_text(n);});print(values);",
    );
    let binding = unit.modules()["main.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "values")
        .unwrap();
    assert_eq!(binding.ty, Some(Type::List(Box::new(Type::Text))));
}
