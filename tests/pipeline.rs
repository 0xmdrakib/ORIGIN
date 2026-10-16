use origin_lang::{
    compile,
    diagnostic::position,
    edit::{RenameRequest, rename},
    parse,
};
use serde_json::Value;

fn run(source: &str) -> Vec<String> {
    compile(source).unwrap().run().unwrap()
}
fn error(source: &str) -> String {
    compile(source).unwrap_err().code
}
fn request(source: &str, name: &str, new_name: &str) -> RenameRequest {
    let unit = compile(source).unwrap();
    let id = unit
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == name)
        .unwrap()
        .id
        .clone();
    RenameRequest {
        schema_version: "origin.rename/0.18".into(),
        expected_source: source.into(),
        symbol_id: id,
        new_name: new_name.into(),
    }
}

#[test]
fn example_runs_through_real_pipeline() {
    assert_eq!(
        run(include_str!("../examples/hello.origin")),
        ["Hello from ORIGIN", "42", "true"]
    );
}

#[test]
fn precedence_associativity_and_unary_are_defined() {
    assert_eq!(
        run(
            "print(2 + 3 * 4); print((2 + 3) * 4); print(10 - 3 - 2); print(-3 * -2); print(!false); print(9 / 2); print(-9 / 2);"
        ),
        ["14", "20", "5", "6", "true", "4", "-4"]
    );
}

#[test]
fn all_binary_operators_and_text() {
    assert_eq!(
        run(
            r#"print(2 < 3); print(2 <= 2); print(3 > 2); print(3 >= 3); print(2 != 3); print(true == false); print("a" + "β"); print("x" == "x");"#
        ),
        [
            "true", "true", "true", "true", "true", "false", "aβ", "true"
        ]
    );
}

#[test]
fn function_forward_calls_and_unit_return() {
    assert_eq!(
        run(
            "print(twice(3)); fn twice(n: Int) -> Int { return add(n, n); } fn add(a: Int, b: Int) -> Int { return a + b; } fn greet() { print(7); return; } greet();"
        ),
        ["6", "7"]
    );
}

#[test]
fn functions_have_separate_scopes_and_no_script_capture() {
    assert_eq!(
        run(
            "fn first(x: Int) -> Int { return x; } fn second(x: Int) -> Int { return x; } print(first(1) + second(2));"
        ),
        ["3"]
    );
    assert_eq!(error("let x = 1; fn get() -> Int { return x; }"), "E0206");
}

#[test]
fn lossless_tokens_preserve_unicode_comments_crlf_and_escapes() {
    let source = "// β🙂\r\nlet x = \"hello\\n\\u03b2\";\r\nprint(x); // end\n";
    let snapshot = parse(source).unwrap();
    let recovered: String = snapshot
        .tokens
        .iter()
        .map(|t| &source[t.span.start..t.span.end])
        .collect();
    assert_eq!(source, recovered);
    assert_eq!(run(source), ["hello\nβ"]);
}

#[test]
fn lexical_and_syntax_errors_have_precise_spans() {
    let e = compile("let x = @;").unwrap_err();
    assert_eq!((e.code.as_str(), e.span.start, e.span.end), ("E0001", 8, 9));
    assert_eq!(error("print(1)"), "E0100");
    assert_eq!(error("fn f() {"), "E0100");
    assert_eq!(error("let x = ;"), "E0104");
    assert_eq!(error("print(\"bad);"), "E0002");
    assert_eq!(error(r#"print("\q");"#), "E0003");
    assert_eq!(error("let x: Mystery = 1;"), "E0220");
}

#[test]
fn diagnostic_columns_and_byte_ranges_are_distinct() {
    let source = "// 🙂\r\nlet x = \"β\"; @";
    let e = compile(source).unwrap_err();
    assert_eq!(&source[e.span.start..e.span.end], "@");
    assert_eq!(position(source, e.span.start), (2, 14));
}

#[test]
fn checker_rejects_invalid_bindings_types_and_calls() {
    let cases = [
        ("let x: Int = true;", "E0203"),
        ("print(unknown);", "E0206"),
        ("missing();", "E0207"),
        ("let x = x;", "E0206"),
        ("let x = 1; let x = 2;", "E0201"),
        ("fn f(a: Int, a: Int) {}", "E0201"),
        ("fn f() {} fn f() {}", "E0201"),
        ("let print = 1;", "E0201"),
        ("fn f() {} let f = 1;", "E0201"),
        ("fn f() -> Int {}", "E0202"),
        ("fn f() -> Int { return true; }", "E0203"),
        ("fn f() { return; print(1); }", "E0204"),
        ("return 1;", "E0205"),
        ("print();", "E0208"),
        ("print(1, 2);", "E0208"),
        ("print(print(1));", "E0209"),
        ("fn f(x: Int) {} f(true);", "E0203"),
        ("fn f(x: Int) {} f();", "E0208"),
        ("print(true + false);", "E0203"),
        ("print(1 + \"a\");", "E0203"),
        ("print(!1);", "E0203"),
    ];
    for (source, code) in cases {
        assert_eq!(error(source), code, "{source}");
    }
}

#[test]
fn checked_arithmetic_and_runtime_failures_are_diagnostics() {
    for (source, code) in [
        ("print(9223372036854775807 + 1);", "E0302"),
        ("print(9223372036854775807 * 2);", "E0302"),
        ("print((-9223372036854775807 - 1) / -1);", "E0302"),
        ("print(-(-9223372036854775807 - 1));", "E0302"),
        ("print(1 / 0);", "E0304"),
        ("fn recurse() { recurse(); } recurse();", "E0301"),
    ] {
        assert_eq!(compile(source).unwrap().run().unwrap_err().code, code);
    }
    assert_eq!(error("print(9223372036854775808);"), "E0103");
}

#[test]
fn limits_cover_left_deep_trees_and_parentheses() {
    let nested = format!("print({}1{});", "(".repeat(150), ")".repeat(150));
    assert_eq!(error(&nested), "E0102");
    let chain = format!("print({});", vec!["1"; 5000].join("+"));
    assert_eq!(error(&chain), "E0102");
    assert_eq!(error(&" ".repeat(1_048_577)), "E0004");
}

#[test]
fn execution_and_text_growth_are_bounded() {
    let statements = "let x = 1;".replace("x", "unused");
    let many = "1;".repeat(6000);
    assert_eq!(compile(&many).unwrap().run().unwrap_err().code, "E0300");
    assert_eq!(run(&statements), Vec::<String>::new());
    let big = format!("let x = \"{}\"; print(x); print(x);", "a".repeat(600_000));
    assert_eq!(compile(&big).unwrap().run().unwrap_err().code, "E0305");
    let growing = format!("let x = \"{}\"; let y = x + x;", "a".repeat(600_000));
    assert_eq!(compile(&growing).unwrap().run().unwrap_err().code, "E0303");
}

#[test]
fn semantic_schema_has_golden_contract_and_is_deterministic() {
    let source = "let x = 1;\nprint(x);\n";
    let actual = compile(source).unwrap().inspect();
    let golden: Value = serde_json::from_str(include_str!("fixtures/inspection.json")).unwrap();
    assert_eq!(actual, golden);
    assert_eq!(
        serde_json::to_string(&actual).unwrap(),
        serde_json::to_string(&compile(source).unwrap().inspect()).unwrap()
    );
    assert_eq!(
        serde_json::to_string(&parse(source).unwrap()).unwrap(),
        serde_json::to_string(&parse(source).unwrap()).unwrap()
    );
}

#[test]
fn semantic_references_resolve_and_function_dependencies_are_explicit() {
    let unit = compile("fn plus(x: Int) -> Int { return x + 1; } print(plus(4));").unwrap();
    for reference in &unit.semantic().references {
        assert!(
            unit.semantic()
                .symbols
                .iter()
                .any(|s| s.id == reference.symbol_id)
        );
    }
    let function = unit
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "plus")
        .unwrap();
    assert!(
        unit.semantic()
            .dependencies
            .iter()
            .any(|d| d.from == "module" && d.to == function.id && d.kind == "call")
    );
    assert!(
        unit.semantic()
            .dependencies
            .iter()
            .any(|d| d.from == function.id && d.kind == "read")
    );
}

#[test]
fn rename_is_source_preserving_and_handles_offset_changes() {
    let source = "// β: x\r\nlet x = 20 + 22; // x\r\nprint(x); print(\"x\");";
    let preview = rename(&compile(source).unwrap(), &request(source, "x", "answer")).unwrap();
    assert_eq!(
        preview.new_source,
        "// β: x\r\nlet answer = 20 + 22; // x\r\nprint(answer); print(\"x\");"
    );
    assert_eq!(run(source), run(&preview.new_source));
    assert_eq!(preview.edits.len(), 2);
    assert_eq!(preview.base_source, source);
    let shorter = rename(
        &compile(&preview.new_source).unwrap(),
        &request(&preview.new_source, "answer", "a"),
    )
    .unwrap();
    assert_eq!(run(&shorter.new_source), ["42", "x"]);
}

#[test]
fn rename_handles_functions_forward_calls_and_recursion() {
    let source = "print(add(1)); fn add(x: Int) -> Int { return x + 1; }";
    let preview = rename(
        &compile(source).unwrap(),
        &request(source, "add", "increment"),
    )
    .unwrap();
    assert_eq!(run(&preview.new_source), ["2"]);
    let recursive = "fn again() { again(); }";
    let preview = rename(
        &compile(recursive).unwrap(),
        &request(recursive, "again", "recur"),
    )
    .unwrap();
    assert_eq!(preview.edits.len(), 2);
}

#[test]
fn rename_is_symbol_based_across_independent_scopes() {
    let source =
        "fn a(x: Int) -> Int { return x; } fn b(x: Int) -> Int { return x; } print(a(1) + b(2));";
    let preview = rename(&compile(source).unwrap(), &request(source, "x", "input")).unwrap();
    assert!(
        preview
            .new_source
            .contains("fn a(input: Int) -> Int { return input; }")
    );
    assert!(
        preview
            .new_source
            .contains("fn b(x: Int) -> Int { return x; }")
    );
    assert_eq!(run(&preview.new_source), run(source));
}

#[test]
fn rename_rejects_stale_versions_names_builtins_and_collisions() {
    let source = "let x = 1; let y = 2; print(x + y);";
    let unit = compile(source).unwrap();
    let mut req = request(source, "x", "y");
    assert_eq!(rename(&unit, &req).unwrap_err().code, "E0405");
    req.new_name = "print".into();
    assert_eq!(rename(&unit, &req).unwrap_err().code, "E0405");
    for name in ["let", "x y", "β", "1abc", ""] {
        req.new_name = name.into();
        assert_eq!(rename(&unit, &req).unwrap_err().code, "E0404");
    }
    req = request(source, "x", "answer");
    req.expected_source.push(' ');
    assert_eq!(rename(&unit, &req).unwrap_err().code, "E0401");
    req.expected_source = source.into();
    req.schema_version = "origin.rename/9".into();
    assert_eq!(rename(&unit, &req).unwrap_err().code, "E0400");
    req.schema_version = "origin.rename/0.18".into();
    req.symbol_id = "s9999".into();
    assert_eq!(rename(&unit, &req).unwrap_err().code, "E0402");
    req.symbol_id = "builtin:print".into();
    assert_eq!(rename(&unit, &req).unwrap_err().code, "E0403");
}

#[test]
fn rename_to_same_name_is_valid_noop() {
    let source = "let x = 1; print(x);";
    assert_eq!(
        rename(&compile(source).unwrap(), &request(source, "x", "x"))
            .unwrap()
            .new_source,
        source
    );
}

#[test]
fn generated_arithmetic_agrees_with_independent_integer_evaluation() {
    for a in -8..9 {
        for b in -8..9 {
            let source = format!("print(({a}) + ({b}) * 3);");
            assert_eq!(run(&source), [(a + b * 3).to_string()]);
        }
    }
}

#[test]
fn bounded_malformed_input_corpus_does_not_panic() {
    let alphabet: Vec<char> = "fn let return(){};,:+-*/!=<>012\"\\\n abcβ🙂"
        .chars()
        .collect();
    let mut seed = 7u64;
    for _ in 0..1500 {
        let mut source = String::new();
        for _ in 0..64 {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            source.push(alphabet[(seed >> 32) as usize % alphabet.len()]);
        }
        let _ = compile(&source);
    }
}

#[test]
fn side_effects_follow_left_to_right_argument_and_operand_order() {
    let source = "fn mark(x: Int) -> Int { print(x); return x; } fn add(a: Int, b: Int) -> Int { return a + b; } print(add(mark(1), mark(2))); print(mark(4) * mark(5));";
    assert_eq!(run(source), ["1", "2", "3", "4", "5", "20"]);
}

#[test]
fn runtime_failure_discards_buffered_output() {
    let unit = compile("print(1); print(2 / 0);").unwrap();
    assert_eq!(unit.run().unwrap_err().code, "E0304");
}

#[test]
fn deep_valid_syntax_can_be_checked_and_serialized_without_host_failure() {
    let source = format!("let x = {}1;", "-".repeat(120));
    let unit = compile(&source).unwrap();
    assert!(
        serde_json::to_string(unit.syntax())
            .unwrap()
            .contains("negate")
    );
    assert_eq!(unit.run().unwrap_err().code, "E0301");
}

#[test]
fn deep_binary_expression_stays_checkable_with_generic_type_metadata() {
    let source = format!("let x=1{};", "+1".repeat(120));
    let c = compile(&source).unwrap();
    assert!(serde_json::to_string(c.semantic()).unwrap().contains("Int"));
}

#[test]
fn deep_named_calls_report_a_checked_limit_without_overflowing_the_host_stack() {
    for declaration in [
        "fn id(x:Int)->Int{return x;}",
        "fn id<T>(x:T)->T{return x;}",
    ] {
        let source = format!(
            "{declaration} let x={}1{};",
            "id(".repeat(120),
            ")".repeat(120)
        );
        assert!(matches!(
            compile(&source).unwrap_err().code.as_str(),
            "E0244" | "E0242"
        ));
    }
}

#[test]
fn deep_field_index_chains_are_checked_without_host_stack_failure() {
    let source = format!(
        "record Node{{next:List<Node>}} let n=Node(next:[]); let x=n{};",
        ".next[0]".repeat(60)
    );
    compile(&source).unwrap();
}
