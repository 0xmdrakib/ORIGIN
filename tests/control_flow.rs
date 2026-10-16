use origin_lang::{
    compile,
    edit::{RenameRequest, rename},
};
use std::collections::BTreeSet;

fn run(source: &str) -> Vec<String> {
    compile(source).unwrap().run().unwrap()
}
fn code(source: &str) -> String {
    compile(source).unwrap_err().code
}
fn rename_named(source: &str, name: &str, replacement: &str) -> String {
    let unit = compile(source).unwrap();
    let symbol = unit
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == name)
        .unwrap();
    rename(
        &unit,
        &RenameRequest {
            schema_version: "origin.rename/0.18".into(),
            expected_source: source.into(),
            symbol_id: symbol.id.clone(),
            new_name: replacement.into(),
        },
    )
    .unwrap()
    .new_source
}

#[test]
fn algorithm_example_exercises_recursion_iteration_and_loop_exits() {
    assert_eq!(
        run(include_str!("../examples/algorithms.origin")),
        ["3628800", "21", "true", "25"]
    );
}

#[test]
fn conditional_selects_only_one_branch_and_supports_else_if() {
    let source = "if false { print(1 / 0); } else if 2 < 3 { print(2); } else { print(3); } if false { print(4); } if true { print(5); }";
    assert_eq!(run(source), ["2", "5"]);
}

#[test]
fn loops_mutate_outer_bindings_and_recreate_body_locals() {
    assert_eq!(
        run(
            "var count = 0; var total = 0; while count < 5 { let next = count + 1; count = next; total = total + count; } print(total); print(count);"
        ),
        ["15", "5"]
    );
}

#[test]
fn branch_and_block_locals_do_not_leak_or_collide_between_siblings() {
    assert_eq!(
        run(
            "if true { let value = 1; print(value); } else { let value = 2; print(value); } { let value = 3; print(value); } { let value = 4; print(value); }"
        ),
        ["1", "3", "4"]
    );
    assert_eq!(code("if true { let local = 1; } print(local);"), "E0206");
    assert_eq!(code("while false { var local = 1; } local = 2;"), "E0206");
    assert_eq!(code("let outer = 1; { let outer = 2; }"), "E0201");
}

#[test]
fn mutation_is_explicit_type_preserving_and_cannot_reassign_parameters() {
    assert_eq!(
        run(
            "var x: Int = 1; x = x + 2; print(x); var label = \"a\"; label = label + \"b\"; print(label); var enabled = false; enabled = true; print(enabled);"
        ),
        ["3", "ab", "true"]
    );
    for (source, expected) in [
        ("let x = 1; x = 2;", "E0210"),
        ("var x = 1; x = true;", "E0203"),
        ("unknown = 2;", "E0206"),
        ("fn f(x: Int) { x = 2; }", "E0210"),
        ("var x = x;", "E0206"),
    ] {
        assert_eq!(code(source), expected, "{source}");
    }
}

#[test]
fn break_and_continue_affect_only_innermost_loop() {
    let source = "var outer = 0; var total = 0; while outer < 3 { outer = outer + 1; var inner = 0; while inner < 5 { inner = inner + 1; if inner == 2 { continue; } if inner == 4 { break; } total = total + outer * inner; } } print(total);";
    assert_eq!(run(source), ["24"]);
    assert_eq!(run("while true { { break; } } print(1);"), ["1"]);
}

#[test]
fn loop_exits_require_lexical_loop_context_and_do_not_cross_functions() {
    for (source, expected) in [
        ("break;", "E0211"),
        ("continue;", "E0212"),
        ("if true { break; }", "E0211"),
        ("fn f() { continue; } while true { f(); break; }", "E0212"),
    ] {
        assert_eq!(code(source), expected);
    }
}

#[test]
fn functions_return_through_nested_branches_blocks_and_loops() {
    let source = "fn sign(x: Int) -> Int { if x < 0 { return -1; } else if x == 0 { return 0; } else { return 1; } } fn find() -> Int { var x = 0; while x < 9 { x = x + 1; if x == 4 { { return x; } } } return -1; } print(sign(-4)); print(sign(0)); print(sign(8)); print(find());";
    assert_eq!(run(source), ["-1", "0", "1", "4"]);
}

#[test]
fn return_analysis_checks_all_paths_and_unreachable_code() {
    for (source, expected) in [
        ("fn f(x: Bool) -> Int { if x { return 1; } }", "E0202"),
        ("fn f() -> Int { while true { return 1; } }", "E0202"),
        (
            "fn f(x: Bool) -> Int { if x { return 1; } else { return false; } }",
            "E0203",
        ),
        (
            "fn f() { if true { return; } else { return; } print(1); }",
            "E0204",
        ),
        ("while true { break; print(1); }", "E0204"),
        ("while true { continue; print(1); }", "E0204"),
        (
            "while true { if true { break; } else { continue; } print(1); }",
            "E0204",
        ),
        (
            "fn f(x: Bool) -> Int { while x { if x { return 1; } else { break; } } }",
            "E0202",
        ),
    ] {
        assert_eq!(code(source), expected, "{source}");
    }
}

#[test]
fn boolean_short_circuit_skips_effects_but_checker_checks_both_sides() {
    let source = "fn effect() -> Bool { print(9); return true; } print(false && effect()); print(true || effect()); print(true && effect()); print(false || effect()); print(false && (1 / 0 == 0)); print(true || (1 / 0 == 0));";
    assert_eq!(
        run(source),
        ["false", "true", "9", "true", "9", "true", "false", "true"]
    );
    assert_eq!(code("print(false && 1);"), "E0203");
    assert_eq!(code("print(true || unknown);"), "E0206");
}

#[test]
fn operator_precedence_and_signed_remainder_are_defined() {
    assert_eq!(
        run(
            "print(true || false && false); print((true || false) && false); print(2 + 3 * 4 == 14 && !false); print(17 % 5 * 2); print(-17 % 5); print(17 % -5);"
        ),
        ["true", "false", "true", "4", "-2", "2"]
    );
    for (source, expected) in [
        ("print(1 % 0);", "E0306"),
        ("print((-9223372036854775807 - 1) % -1);", "E0302"),
    ] {
        assert_eq!(compile(source).unwrap().run().unwrap_err().code, expected);
    }
}

#[test]
fn conditions_require_bool_and_unselected_branches_are_type_checked() {
    for source in ["if 1 {}", "while 1 {}", "if false { print(missing); }"] {
        assert!(compile(source).is_err(), "{source}");
    }
    assert_eq!(code("if true {} else print(1);"), "E0106");
    assert_eq!(code("if true {"), "E0100");
}

#[test]
fn empty_infinite_loop_and_continue_are_bounded_by_fuel() {
    for source in ["while true {}", "while true { continue; }"] {
        assert_eq!(compile(source).unwrap().run().unwrap_err().code, "E0300");
    }
}

#[test]
fn parser_and_runtime_bound_nested_statement_stacks() {
    let too_deep = format!("{}print(1);{}", "if true {".repeat(80), "}".repeat(80));
    assert_eq!(code(&too_deep), "E0105");
    let else_chain = format!("{}{{ print(1); }}", "if false {} else ".repeat(80));
    assert_eq!(code(&else_chain), "E0105");
    let deep = format!("{}print(1);{}", "if true {".repeat(60), "}".repeat(60));
    assert_eq!(compile(&deep).unwrap().run().unwrap_err().code, "E0301");
    let recursive = format!(
        "fn f() {{ {}f();{} }} f();",
        "if true {".repeat(20),
        "}".repeat(20)
    );
    assert_eq!(
        compile(&recursive).unwrap().run().unwrap_err().code,
        "E0301"
    );
}

#[test]
fn semantic_model_exposes_mutability_scopes_and_write_references() {
    let source = "var x = 0; while x < 2 { let next = x + 1; x = next; } print(x);";
    let unit = compile(source).unwrap();
    let model = unit.semantic();
    let x = model.symbols.iter().find(|s| s.name == "x").unwrap();
    assert!(x.mutable);
    assert_eq!(x.scope, "script");
    assert!(
        model
            .references
            .iter()
            .any(|r| r.symbol_id == x.id && r.role == "write")
    );
    assert!(
        model
            .dependencies
            .iter()
            .any(|d| d.to == x.id && d.kind == "write")
    );
    let ids: BTreeSet<_> = model.scopes.iter().map(|s| s.id.as_str()).collect();
    assert_eq!(ids.len(), model.scopes.len());
    for scope in &model.scopes {
        if let Some(parent) = &scope.parent {
            assert!(ids.contains(parent.as_str()));
        }
    }
    for symbol in &model.symbols {
        assert!(ids.contains(symbol.scope.as_str()));
    }
    for reference in &model.references {
        assert!(ids.contains(reference.scope.as_str()));
    }
}

#[test]
fn rename_updates_reads_and_writes_through_nested_scopes() {
    let source = "var x = 0; while x < 4 { x = x + 1; if x == 2 { print(x); } } print(x);";
    let updated = rename_named(source, "x", "counter");
    assert_eq!(run(&updated), ["2", "4"]);
    assert_eq!(run(&updated), run(source));
    assert!(!updated.contains(" x"));
}

#[test]
fn rename_in_one_sibling_scope_leaves_same_named_other_binding_untouched() {
    let source =
        "{ var local = 1; local = local + 1; print(local); } { var local = 7; print(local); }";
    let updated = rename_named(source, "local", "changed");
    assert!(updated.contains("{ var local = 7; print(local); }"));
    assert_eq!(run(&updated), ["2", "7"]);
}

#[test]
fn rename_cannot_capture_an_active_enclosing_binding() {
    let source = "var outer = 1; { var inner = 2; inner = outer; print(inner); }";
    let unit = compile(source).unwrap();
    let inner = unit
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "inner")
        .unwrap();
    let req = RenameRequest {
        schema_version: "origin.rename/0.18".into(),
        expected_source: source.into(),
        symbol_id: inner.id.clone(),
        new_name: "outer".into(),
    };
    assert_eq!(rename(&unit, &req).unwrap_err().code, "E0405");
}

#[test]
fn new_reserved_words_are_rejected_as_rename_targets() {
    let source = "let value = 1; print(value);";
    let unit = compile(source).unwrap();
    let value = unit
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "value")
        .unwrap();
    for keyword in ["if", "else", "while", "break", "continue", "var"] {
        let req = RenameRequest {
            schema_version: "origin.rename/0.18".into(),
            expected_source: source.into(),
            symbol_id: value.id.clone(),
            new_name: keyword.into(),
        };
        assert_eq!(rename(&unit, &req).unwrap_err().code, "E0404");
    }
    let req = RenameRequest {
        schema_version: "origin.rename/0.1".into(),
        expected_source: source.into(),
        symbol_id: value.id.clone(),
        new_name: "number".into(),
    };
    assert_eq!(rename(&unit, &req).unwrap_err().code, "E0400");
}

#[test]
fn generated_primality_agrees_with_independent_divisor_enumeration() {
    let definition = "fn prime(n: Int) -> Bool { if n < 2 { return false; } var d = 2; while d * d <= n { if n % d == 0 { return false; } d = d + 1; } return true; }";
    for n in 0..250 {
        let expected = n >= 2 && (2..n).all(|d| n % d != 0);
        assert_eq!(
            run(&format!("{definition} print(prime({n}));")),
            [expected.to_string()],
            "n={n}"
        );
    }
}

#[test]
fn generated_iterative_gcd_agrees_with_independent_subtraction() {
    let definition = "fn gcd(a: Int, b: Int) -> Int { var x = a; var y = b; while y != 0 { let r = x % y; x = y; y = r; } return x; }";
    for a in 1..16 {
        for b in 1..16 {
            let (mut x, mut y) = (a, b);
            while x != y {
                if x > y {
                    x -= y;
                } else {
                    y -= x;
                }
            }
            assert_eq!(
                run(&format!("{definition} print(gcd({a}, {b}));")),
                [x.to_string()]
            );
        }
    }
}
