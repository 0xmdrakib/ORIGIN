use origin_lang::{
    compile, format::format, parse, parse_recovering, project, protocol, semantic::SymbolKind,
    stdlib,
};
use std::collections::BTreeMap;
fn files(source: &str) -> BTreeMap<String, String> {
    BTreeMap::from([("main.origin".into(), source.into())])
}
fn checked(source: &str) -> project::ProjectCompilation {
    project::compile_project("main.origin", &files(source)).unwrap()
}
fn run(source: &str) -> Vec<String> {
    checked(source).run().unwrap()
}
fn error(source: &str) -> String {
    project::compile_project("main.origin", &files(source))
        .unwrap_err()
        .diagnostic
        .code
}
const IMPORT: &str = "import \"std:result\" as result; ";

#[test]
fn standard_decimal_parser_returns_typed_values_and_errors_across_engines() {
    let project = checked(
        r#"import "std:number" as n;
           import "std:result" as r;
           fn read(text: Text) -> r.Result<Int, n.ParseError> {
               let value = n.parse_decimal(text)?;
               return r.ok(value);
           }
           for text in ["9223372036854775807", "-9223372036854775808",
                        "9223372036854775808", "-9223372036854775809", "100000000000000000000",
                        " +00042 ", "-0", "  ", "+", "-", "+1🧪2", "১২", "1 2", "1.5", "0x10", "7"] {
               print(read(text));
           }"#,
    );
    let expected = [
        "Ok{value: 9223372036854775807}",
        "Ok{value: -9223372036854775808}",
        "Err{error: Overflow{}}",
        "Err{error: Overflow{}}",
        "Err{error: Overflow{}}",
        "Ok{value: 42}",
        "Ok{value: 0}",
        "Err{error: Empty{}}",
        "Err{error: Invalid{position: 1}}",
        "Err{error: Invalid{position: 1}}",
        "Err{error: Invalid{position: 2}}",
        "Err{error: Invalid{position: 0}}",
        "Err{error: Invalid{position: 1}}",
        "Err{error: Invalid{position: 1}}",
        "Err{error: Invalid{position: 1}}",
        "Ok{value: 7}",
    ];
    assert_eq!(project.run().unwrap(), expected);
    let ir = project.lower_ir().unwrap();
    assert_eq!(ir.run_reference().unwrap(), expected);
    assert_eq!(ir.run().unwrap(), expected);
}

#[test]
fn standard_result_success_unwraps_and_error_returns_from_current_function() {
    let source = format!(
        "{IMPORT} fn take(flag:Bool)->result.Result<Int,Text>{{if flag{{return result.err(\"bad\");}}return result.ok(4);}} fn use(flag:Bool)->result.Result<Text,Text>{{let n=take(flag)?;print(n);return result.ok(to_text(n+1));}} print(use(false));print(use(true));print(\"continued\");"
    );
    assert_eq!(
        run(&source),
        ["4", "Ok{value: \"5\"}", "Err{error: \"bad\"}", "continued"]
    );
}
#[test]
fn propagation_supplies_error_context_for_generic_calls_and_constructors() {
    assert_eq!(
        run(&format!(
            "{IMPORT} fn f<T,E>(x:T)->result.Result<T,E>{{let value=result.ok(x)?;return result.Result::Ok(value:value);}} fn g()->result.Result<Int,Text>{{let a=result.Result::Ok(value:3)?;return result.ok(a);}} print(f::<Int,Text>(2));print(g());"
        )),
        ["Ok{value: 2}", "Ok{value: 3}"]
    );
}
#[test]
fn propagation_rejects_scripts_non_result_returns_impostors_and_error_conversion() {
    for (source, code) in [
        (format!("{IMPORT} result.ok::<Int,Text>(1)?;"), "E0250"),
        (
            format!("{IMPORT} fn f()->Int{{return result.ok::<Int,Text>(1)?;}}"),
            "E0250",
        ),
        (
            format!("{IMPORT} fn f()->result.Result<Int,Text>{{let x=1?;return result.ok(x);}}"),
            "E0251",
        ),
        (
            format!(
                "{IMPORT} enum Result<T,E>{{Ok{{value:T}},Err{{error:E}}}} fn f()->result.Result<Int,Text>{{let x=Result::<Int,Text>::Ok(value:1)?;return result.ok(x);}}"
            ),
            "E0251",
        ),
        (
            format!(
                "{IMPORT} fn f()->result.Result<Int,Text>{{let r=result.ok::<Int,Bool>(1);let x=r?;return result.ok(x);}}"
            ),
            "E0252",
        ),
    ] {
        assert_eq!(error(&source), code, "{source}");
    }
    assert_eq!(compile("let x=1?;").unwrap_err().code, "E0250");
}
#[test]
fn argument_failure_exits_the_caller_before_later_arguments_or_callee_start() {
    let source = format!(
        "{IMPORT} fn bad()->result.Result<Int,Text>{{print(\"operand\");return result.err(\"bad\");}} fn later()->Int{{print(\"later\");return 8;}} fn called(a:Int,b:Int)->result.Result<Int,Text>{{print(\"callee\");return result.ok(a+b);}} fn caller()->result.Result<Int,Text>{{return called(bad()?,later());}} print(caller());"
    );
    assert_eq!(run(&source), ["operand", "Err{error: \"bad\"}"]);
}
#[test]
fn callee_error_value_does_not_implicitly_propagate_through_a_plain_call() {
    assert_eq!(
        run(&format!(
            "{IMPORT} fn inner()->result.Result<Int,Text>{{let x=result.err::<Int,Text>(\"bad\")?;return result.ok(x);}} fn outer()->result.Result<Int,Text>{{let r=inner();print(\"handled\");return result.ok(result.unwrap_or(r,9));}} print(outer());"
        )),
        ["handled", "Ok{value: 9}"]
    );
}
#[test]
fn later_list_fields_and_binary_operands_are_skipped_on_failure() {
    let source = format!(
        "{IMPORT} record Pair{{a:Int,b:Int}} fn bad()->result.Result<Int,Text>{{return result.err(\"bad\");}} fn later()->Int{{print(\"later\");return 9;}} fn list()->result.Result<List<Int>,Text>{{return result.ok([bad()?,later()]);}} fn fields()->result.Result<Pair,Text>{{return result.ok(Pair(a:bad()?,b:later()));}} fn binary()->result.Result<Int,Text>{{return result.ok(bad()?+later());}} print(list());print(fields());print(binary());"
    );
    assert_eq!(
        run(&source),
        [
            "Err{error: \"bad\"}",
            "Err{error: \"bad\"}",
            "Err{error: \"bad\"}"
        ]
    );
}
#[test]
fn assignment_path_failure_skips_rhs_and_rhs_failure_does_not_commit_an_update() {
    let source = format!(
        "{IMPORT} fn bad()->result.Result<Int,Text>{{return result.err(\"bad\");}} fn rhs()->Int{{print(\"rhs\");return 1;}} fn f()->result.Result<Int,Text>{{var xs=[7];xs[bad()?]=rhs();return result.ok(xs[0]);}} fn g()->result.Result<Int,Text>{{var xs=[7];xs[0]=bad()?;return result.ok(xs[0]);}} print(f());print(g());"
    );
    assert_eq!(run(&source), ["Err{error: \"bad\"}", "Err{error: \"bad\"}"]);
}
#[test]
fn propagation_in_loop_match_and_boolean_conditions_preserves_control_flow() {
    let source = format!(
        "{IMPORT} fn flag()->result.Result<Bool,Text>{{print(\"flag\");return result.err(\"bad\");}} fn short()->result.Result<Bool,Text>{{let a=false&&flag()?;let b=true||flag()?;return result.ok(a||b);}} fn looping()->result.Result<Int,Text>{{var n=0;while n<3{{n=n+1;if flag()?{{continue;}}}}return result.ok(n);}} fn matching()->result.Result<Int,Text>{{match result.ok::<Int,Text>(3){{result.Result::Ok{{value:x}}=>{{let y=result.err::<Int,Text>(\"bad\")?;return result.ok(x+y);}} result.Result::Err{{error:e}}=>{{return result.err(e);}}}}}} print(short());print(looping());print(matching());"
    );
    assert_eq!(
        run(&source),
        [
            "Ok{value: true}",
            "flag",
            "Err{error: \"bad\"}",
            "Err{error: \"bad\"}"
        ]
    );
}
#[test]
fn nested_question_chains_and_postfix_indexing_have_checked_precedence() {
    assert_eq!(
        run(&format!(
            "{IMPORT} record Row{{xs:List<Int>}} fn f()->result.Result<Int,Text>{{let n:Int=result.ok(result.ok(4))??;let row=result.ok::<Row,Text>(Row(xs:[n]))?;return result.ok(result.ok::<List<Int>,Text>(row.xs)?[0]);}} print(f());"
        )),
        ["Ok{value: 4}"]
    );
}
#[test]
fn traps_are_not_converted_into_recoverable_errors() {
    let source = format!(
        "{IMPORT} fn f()->result.Result<Int,Text>{{print(\"before\");let x=result.ok::<Int,Text>(1/0)?;return result.ok(x);}} print(f());"
    );
    assert_eq!(checked(&source).run().unwrap_err().diagnostic.code, "E0304");
}
#[test]
fn propagation_keeps_success_copy_isolation_and_unit_results() {
    let source = format!(
        "{IMPORT} fn unit(){{}} fn f()->result.Result<List<Int>,Text>{{let original=[1];var copy=result.ok::<List<Int>,Text>(original)?;copy[0]=2;result.ok::<Unit,Text>(unit())?;print(original);return result.ok(copy);}} print(f());"
    );
    assert_eq!(run(&source), ["[1]", "Ok{value: [2]}"]);
}
#[test]
fn question_formatting_recovery_and_assignment_target_rejection_are_source_bound() {
    let source = format!(
        "{IMPORT} fn f()->result.Result<Int,Text>{{let x=result.ok(2) ?;return result.ok(x+1);}} print(f());"
    );
    let formatted = format(&source).unwrap().formatted_source;
    assert!(formatted.contains("result.ok(2)?;"));
    assert!(!format(&formatted).unwrap().changed);
    assert_eq!(run(&source), run(&formatted));
    let ast = parse(&source).unwrap();
    assert!(serde_json::to_string(&ast).unwrap().contains("propagate"));
    assert!(
        !parse_recovering("let x=?;let good=1;")
            .unwrap()
            .syntax_valid()
    );
    assert_eq!(parse("let r=1;r?=2;").unwrap_err().code, "E0109");
}
#[test]
fn propagation_contracts_are_typed_and_project_rename_preserves_them() {
    let source = format!(
        "{IMPORT} enum Error{{Bad}} fn id<T>(x:T)->result.Result<T,Error>{{return result.ok(x);}} fn wrap()->result.Result<Int,Error>{{return result.ok(id(3)?);}} print(wrap());"
    );
    let p = checked(&source);
    let m = p.modules()["main.origin"].semantic();
    assert_eq!(m.propagations.len(), 1);
    let contract = &m.propagations[0];
    assert_eq!(&source[contract.operator.start..contract.operator.end], "?");
    assert!(contract.success_field.starts_with("std:result#s"));
    for name in ["Error", "id", "wrap", "T"] {
        let target = m.symbols.iter().find(|s| s.name == name).unwrap();
        let renamed = project::rename(
            &p,
            &project::ProjectRenameRequest {
                schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
                expected_sources: p
                    .modules()
                    .iter()
                    .map(|(p, m)| (p.clone(), m.syntax().source.clone()))
                    .collect(),
                symbol_id: target.id.clone(),
                new_name: format!("New{name}"),
            },
        )
        .unwrap();
        assert_eq!(
            project::compile_project("main.origin", &renamed.new_sources)
                .unwrap()
                .run()
                .unwrap(),
            ["Ok{value: 3}"]
        );
    }
}
#[test]
fn standard_result_is_owned_readonly_and_cannot_be_shadowed_or_an_entry() {
    assert!(project::compile_project(stdlib::RESULT_KEY, &BTreeMap::new()).is_err());
    let source = format!("{IMPORT} let x=result.ok::<Int,Text>(3);print(x);");
    let mut sources = files(&source);
    sources.insert(stdlib::RESULT_KEY.into(), "enum Result{}".into());
    assert_eq!(
        project::compile_project("main.origin", &sources)
            .unwrap_err()
            .diagnostic
            .code,
        "E0508"
    );
    let p = checked(&source);
    let target = p.modules()[stdlib::RESULT_KEY]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.kind == SymbolKind::Enum)
        .unwrap();
    assert!(
        project::rename(
            &p,
            &project::ProjectRenameRequest {
                schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
                expected_sources: p
                    .modules()
                    .iter()
                    .map(|(p, m)| (p.clone(), m.syntax().source.clone()))
                    .collect(),
                symbol_id: target.id.clone(),
                new_name: "Other".into()
            }
        )
        .is_err()
    );
}

#[test]
fn bare_standard_results_require_intentional_handling_or_explicit_discard() {
    assert_eq!(
        error(&format!("{IMPORT} result.ok::<Int,Text>(1);")),
        "E0254"
    );
    assert_eq!(
        error(&format!(
            "{IMPORT} fn f()->result.Result<result.Result<Int,Text>,Text>{{let r:result.Result<result.Result<Int,Text>,Text>=result.ok(result.ok::<Int,Text>(1));r?;return r;}}"
        )),
        "E0254"
    );
    assert_eq!(
        run(&format!(
            "{IMPORT} result.discard(result.err::<Int,Text>(\"acknowledged\"));let kept=result.ok::<Int,Text>(3);print(result.unwrap_or(kept,0));"
        )),
        ["3"]
    );
}
#[test]
fn generated_propagation_matches_an_independent_manual_match_baseline() {
    for first in -4..5 {
        for second in -4..5 {
            let source = format!(
                "{IMPORT} fn step(x:Int)->result.Result<Int,Text>{{print(x);if x<0{{return result.err(\"negative\");}}return result.ok(x+1);}} fn auto(a:Int,b:Int)->result.Result<Int,Text>{{let x=step(a)?;let y=step(b)?;return result.ok(x+y);}} fn manual(a:Int,b:Int)->result.Result<Int,Text>{{match step(a){{result.Result::Err{{error:e}}=>{{return result.err(e);}} result.Result::Ok{{value:x}}=>{{match step(b){{result.Result::Err{{error:e}}=>{{return result.err(e);}} result.Result::Ok{{value:y}}=>{{return result.ok(x+y);}}}}}}}}}} print(auto({first},{second}));print(manual({first},{second}));"
            );
            let mut half = vec![first.to_string()];
            if first >= 0 {
                half.push(second.to_string());
            }
            half.push(if first < 0 || second < 0 {
                "Err{error: \"negative\"}".to_string()
            } else {
                format!("Ok{{value: {}}}", first + second + 2)
            });
            let expected: Vec<_> = half.iter().chain(half.iter()).cloned().collect();
            assert_eq!(run(&source), expected, "{first},{second}");
        }
    }
}
#[test]
fn repeated_early_returns_restore_runtime_depth_and_local_frames() {
    let source = format!(
        "{IMPORT} fn fail()->result.Result<Int,Text>{{{{{{let r=result.err::<Int,Text>(\"bad\")?;return result.ok(r);}}}}}} var i=0;while i<100{{let r=fail();assert(result.unwrap_or(r,7)==7);i=i+1;}} print(i);"
    );
    assert_eq!(run(&source), ["100"]);
}
#[test]
fn invalid_long_propagation_chains_fail_before_recursive_host_stack_growth() {
    let source = format!(
        "{IMPORT} fn f()->result.Result<Int,Text>{{let value=1{};return result.ok(value);}}",
        "?".repeat(100)
    );
    assert_eq!(error(&source), "E0253");
}

#[test]
fn rigid_error_parameters_and_empty_list_context_remain_exact() {
    assert_eq!(
        run(&format!(
            "{IMPORT} fn f<T,E>(value:T)->result.Result<T,E>{{let x=result.ok(value)?;return result.ok(x);}} fn g()->result.Result<Int,List<Int>>{{let x:Int=result.err([])?;return result.ok(x);}} print(f::<Int,Text>(4));print(g());"
        )),
        ["Ok{value: 4}", "Err{error: []}"]
    );
    assert_eq!(
        error(&format!(
            "{IMPORT} fn wrong<A,B>(r:result.Result<Int,A>)->result.Result<Int,B>{{let x=r?;return result.ok(x);}}"
        )),
        "E0252"
    );
}
#[test]
fn generic_error_parameter_rename_preserves_operator_owned_types() {
    let source = format!(
        "{IMPORT} fn keep<T,E>(value:T)->result.Result<T,E>{{let x=result.ok(value)?;return result.ok(x);}} print(keep::<Int,Text>(3));"
    );
    let p = checked(&source);
    let target = p.modules()["main.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "E" && s.kind == SymbolKind::TypeParameter)
        .unwrap();
    let preview = project::rename(
        &p,
        &project::ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: p
                .modules()
                .iter()
                .map(|(p, m)| (p.clone(), m.syntax().source.clone()))
                .collect(),
            symbol_id: target.id.clone(),
            new_name: "Failure".into(),
        },
    )
    .unwrap();
    assert_eq!(
        project::compile_project("main.origin", &preview.new_sources)
            .unwrap()
            .run()
            .unwrap(),
        ["Ok{value: 3}"]
    );
}
#[test]
fn complete_error_payload_and_pre_propagation_request_rejection_are_preserved() {
    let source = format!(
        "{IMPORT} enum Failure{{Write{{created:Bool,bytes:Int}}}} fn injected()->result.Result<Int,Failure>{{return result.err(Failure::Write(created:true,bytes:3));}} fn forward()->result.Result<Text,Failure>{{let n=injected()?;return result.ok(to_text(n));}} print(forward());"
    );
    assert_eq!(run(&source), ["Err{error: Write{bytes: 3, created: true}}"]);
    let p = checked(&source);
    let target = p.modules()["main.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "forward")
        .unwrap();
    assert!(
        project::rename(
            &p,
            &project::ProjectRenameRequest {
                schema_version: "origin.project-rename/0.6".into(),
                expected_sources: p
                    .modules()
                    .iter()
                    .map(|(p, m)| (p.clone(), m.syntax().source.clone()))
                    .collect(),
                symbol_id: target.id.clone(),
                new_name: "next".into()
            }
        )
        .is_err()
    );
    assert!(!format(stdlib::RESULT_SOURCE).unwrap().changed);
}
