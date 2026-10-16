use origin_lang::lexer::TokenKind as K;
use origin_lang::syntax::StmtKind;
use origin_lang::{compile, edit, format::format, parse, parse_recovering, project, protocol};
use serde_json::Value;
use std::collections::BTreeMap;

fn without_spans(mut value: Value) -> Value {
    match &mut value {
        Value::Object(map) => {
            map.retain(|key, _| !key.ends_with("span"));
            for item in map.values_mut() {
                *item = without_spans(item.take());
            }
        }
        Value::Array(items) => {
            for item in items {
                *item = without_spans(item.take());
            }
        }
        _ => {}
    }
    value
}

fn checked_format(source: &str) -> String {
    let preview = format(source).unwrap();
    assert_eq!(preview.base_source, source);
    assert_eq!(preview.changed, source != preview.formatted_source);
    let second = format(&preview.formatted_source).unwrap();
    assert!(
        !second.changed,
        "formatter is not idempotent: {:?}",
        preview.formatted_source
    );
    assert_eq!(second.formatted_source, preview.formatted_source);
    assert_eq!(
        without_spans(serde_json::to_value(parse(source).unwrap().program).unwrap()),
        without_spans(
            serde_json::to_value(parse(&preview.formatted_source).unwrap().program).unwrap()
        ),
    );
    preview.formatted_source
}

fn checked_recovery(source: &str) -> origin_lang::RecoverySnapshot {
    let recovered = parse_recovering(source).unwrap();
    assert_eq!(recovered.source, source);
    let mut cursor = 0;
    let mut reconstructed = String::new();
    for token in &recovered.tokens {
        assert_eq!(cursor, token.span.start);
        assert!(source.is_char_boundary(token.span.start));
        assert!(source.is_char_boundary(token.span.end));
        reconstructed.push_str(&source[token.span.start..token.span.end]);
        cursor = token.span.end;
    }
    assert_eq!(cursor, source.len());
    assert_eq!(reconstructed, source);
    assert_eq!(recovered.tokens.last().unwrap().kind, Some(K::Eof));
    assert!(recovered.diagnostics.len() <= 100);
    for diagnostic in &recovered.diagnostics {
        assert!(diagnostic.span.start <= diagnostic.span.end);
        assert!(diagnostic.span.end <= source.len());
        assert!(source.is_char_boundary(diagnostic.span.start));
        assert!(source.is_char_boundary(diagnostic.span.end));
    }
    assert!(
        recovered
            .diagnostics
            .windows(2)
            .all(|pair| pair[0].span.start <= pair[1].span.start)
    );
    if recovered.syntax_valid() {
        assert_eq!(
            serde_json::to_value(&recovered.program).unwrap(),
            serde_json::to_value(parse(source).unwrap().program).unwrap()
        );
    }
    recovered
}

#[test]
fn formatter_has_canonical_layout_without_changing_expression_grouping() {
    let source = "fn f(n:Int)->Int{if n<0{return -n;}else if n==0{return 1;}else{return (n+1)*2;}} print(f(-3));";
    let expected = "fn f(n: Int) -> Int {\n    if n < 0 {\n        return -n;\n    } else if n == 0 {\n        return 1;\n    } else {\n        return (n + 1) * 2;\n    }\n}\nprint(f(-3));\n";
    assert_eq!(checked_format(source), expected);
    assert_eq!(
        compile(source).unwrap().run().unwrap(),
        compile(expected).unwrap().run().unwrap()
    );
}

#[test]
fn formatter_distinguishes_generic_angles_comparisons_and_unary_operators() {
    let source =
        "var xs:List<List<Int>>=[[],[1,2,],]; xs[0]=push(xs[0],--1); print(!false&&xs[1][0]>=1);";
    let formatted = checked_format(source);
    assert!(formatted.contains("xs: List<List<Int>> = [[], [1, 2,],];"));
    assert!(formatted.contains("xs[0] = push(xs[0], --1);"));
    assert!(formatted.contains("!false && xs[1][0] >= 1"));
    assert_eq!(compile(&formatted).unwrap().run().unwrap(), ["true"]);
    checked_format("let xs:List<Int>=[]; let ys: List<List<Int>> = [xs];");
    checked_format("print(3--1); print(-(-2)); print(!!true);");
}

#[test]
fn formatter_preserves_comments_text_escape_spelling_and_unicode() {
    let source = "// বাংলা🙂\r\nlet  s=\"\\u03b2\\n// \\\"\"; // trailing  \r\nprint( // argument\r\n s // value\r\n); // end\r\n";
    let formatted = checked_format(source);
    assert_eq!(
        formatted,
        "// বাংলা🙂\nlet s = \"\\u03b2\\n// \\\"\"; // trailing  \nprint( // argument\n    s // value\n); // end\n"
    );
    assert_eq!(
        compile(source).unwrap().run().unwrap(),
        compile(&formatted).unwrap().run().unwrap()
    );
    checked_format("// bare CR\r");
    checked_format("fn f(){ // inside\n} // closing\n// next\nlet xs=[1,// element\n2];");
}

#[test]
fn formatter_respects_comments_between_else_unary_and_type_tokens() {
    let source = "var xs:List< // generic\nInt>=[]; if true{} // branch\nelse{xs=push(xs,- // sign\n1);} print(xs);";
    let formatted = checked_format(source);
    assert!(formatted.contains("} // branch\nelse {"));
    assert!(formatted.contains("- // sign\n"));
    assert_eq!(compile(&formatted).unwrap().run().unwrap(), ["[]"]);
}

#[test]
fn formatter_accepts_semantic_errors_and_independent_importing_files() {
    let source =
        "import \"lib.origin\" as lib; fn wrong()->Int{return false;} print(lib.missing());";
    let formatted = checked_format(source);
    assert!(formatted.starts_with("import \"lib.origin\" as lib;\n"));
    assert!(compile(&formatted).is_err());
    assert!(format("let x = ;").is_err());
    assert!(format("\"unterminated").is_err());
}

#[test]
fn formatter_empty_files_final_newlines_and_size_bounds_are_explicit() {
    assert_eq!(checked_format(" \t\r\n"), "");
    assert_eq!(checked_format("{}"), "{}\n");
    assert_eq!(checked_format("// comment"), "// comment\n");
    let largest = format!("//{}", "a".repeat(1_048_576 - 3));
    assert_eq!(format(&largest).unwrap().formatted_source.len(), 1_048_576);
    assert_eq!(format(&(largest + "a")).unwrap_err().code, "E0600");
    assert_eq!(format(&" ".repeat(1_048_577)).unwrap_err().code, "E0004");
}

#[test]
fn formatter_preserves_real_project_program_behavior_and_rename_workflow() {
    for entry in ["examples/project/main.origin", "examples/data/main.origin"] {
        let original = project::load(entry).unwrap();
        let sources: BTreeMap<_, _> = original
            .sources()
            .into_iter()
            .map(|(path, source)| (path, checked_format(&source)))
            .collect();
        let formatted = project::compile_project(original.entry(), &sources).unwrap();
        assert_eq!(original.run().unwrap(), formatted.run().unwrap());
        assert_eq!(original.sources(), project::load(entry).unwrap().sources());
    }
    let formatted = checked_format("// x stays in comment\nvar x=1; x=x+2;print(x);");
    let compilation = compile(&formatted).unwrap();
    let symbol = compilation
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "x")
        .unwrap();
    let renamed = edit::rename(
        &compilation,
        &edit::RenameRequest {
            schema_version: protocol::RENAME_SCHEMA.into(),
            expected_source: formatted.clone(),
            symbol_id: symbol.id.clone(),
            new_name: "value".into(),
        },
    )
    .unwrap();
    assert!(renamed.new_source.starts_with("// x stays in comment"));
    assert_eq!(compile(&renamed.new_source).unwrap().run().unwrap(), ["3"]);
}

#[test]
fn recovery_on_valid_source_matches_strict_syntax_and_does_not_type_check() {
    for source in [
        "",
        "// β\r\n",
        "let x: Int = false;",
        "import \"lib.origin\" as lib; print(lib.f());",
        include_str!("../examples/data/stats.origin"),
    ] {
        let recovered = checked_recovery(source);
        assert!(recovered.syntax_valid());
        assert!(!recovered.diagnostics_truncated);
    }
    assert!(compile("let x: Int = false;").is_err());
}

#[test]
fn tooling_wire_envelopes_match_deliberately_versioned_golden_fixtures() {
    let recovered = parse_recovering("let x=;\nlet y=;\nprint(3);\n").unwrap();
    let expected: Value = serde_json::from_str(include_str!("fixtures/recovery.json")).unwrap();
    assert_eq!(serde_json::to_value(recovered).unwrap(), expected);
    let preview = format("let x=1;print(x);").unwrap();
    let expected: Value = serde_json::from_str(include_str!("fixtures/format.json")).unwrap();
    assert_eq!(serde_json::to_value(preview).unwrap(), expected);
}

#[test]
fn recovery_reports_independent_errors_and_keeps_following_expression_statements() {
    let recovered = checked_recovery("let x=; print(1); var y: Int=; print(2);");
    assert_eq!(recovered.diagnostics.len(), 2);
    assert_eq!(recovered.program.statements.len(), 2);
    assert!(
        recovered
            .program
            .statements
            .iter()
            .all(|s| matches!(s.kind, StmtKind::Expression { .. }))
    );
}

#[test]
fn recovery_retains_next_declarations_after_missing_semicolons_and_expressions() {
    let recovered = checked_recovery("let a=1\nlet b=2; let c=\nlet d=4; print(d);");
    assert_eq!(recovered.diagnostics.len(), 2);
    assert_eq!(recovered.program.statements.len(), 3);
    let recovered = checked_recovery("let a=1\nprint(2); print(3);");
    assert_eq!(recovered.diagnostics.len(), 1);
    assert_eq!(recovered.program.statements.len(), 2);
}

#[test]
fn recovery_keeps_block_boundaries_and_checks_other_functions() {
    let source = "fn first()->Int {let x=; var ys:List<Int>=[,]; return 42;} fn next()->Int{return 3;} print(next());";
    let recovered = checked_recovery(source);
    assert_eq!(recovered.diagnostics.len(), 2);
    assert_eq!(recovered.program.functions.len(), 2);
    assert_eq!(recovered.program.functions[0].body.statements.len(), 1);
    let recovered = checked_recovery("fn f(){let x=} fn g(){print(1);} print(2);");
    assert_eq!(recovered.diagnostics.len(), 1);
    assert_eq!(recovered.program.functions.len(), 2);
    assert_eq!(recovered.program.functions[1].name.text, "g");
}

#[test]
fn recovery_does_not_promote_failed_function_body_into_the_script() {
    let recovered = checked_recovery(
        "fn broken(a:Int,){let hidden=1; print(hidden);} fn good()->Int{return 2;} print(good());",
    );
    assert_eq!(recovered.diagnostics.len(), 1);
    assert_eq!(recovered.program.functions.len(), 1);
    assert_eq!(recovered.program.functions[0].name.text, "good");
    assert_eq!(recovered.program.statements.len(), 1);
}

#[test]
fn recovery_resumes_at_lines_and_semicolons_with_unmatched_expression_delimiters() {
    for source in [
        "print([1,; let good=2; print(good);",
        "print([1,\nlet good=2; print(good);",
    ] {
        let recovered = checked_recovery(source);
        assert_eq!(recovered.diagnostics.len(), 1);
        assert_eq!(recovered.program.statements.len(), 2);
    }
}

#[test]
fn lexical_recovery_preserves_unknown_unicode_and_closed_invalid_strings() {
    let recovered = checked_recovery("let a=1; β @ let b=2;");
    assert_eq!(recovered.diagnostics.len(), 2);
    assert_eq!(
        recovered.tokens.iter().filter(|t| t.kind.is_none()).count(),
        2
    );
    assert_eq!(recovered.program.statements.len(), 2);
    assert!(!recovered.syntax_valid());
    let recovered = checked_recovery(r#"let bad="\q"; print("good");"#);
    assert!(recovered.diagnostics.iter().any(|d| d.code == "E0003"));
    assert_eq!(recovered.program.statements.len(), 1);
}

#[test]
fn lexical_recovery_stops_unterminated_text_at_newline_and_recovers_later_code() {
    for ending in ["\n", "\r\n"] {
        let source = format!("let bad=\"broken{ending}let good=1; print(good);");
        let recovered = checked_recovery(&source);
        assert!(recovered.diagnostics.iter().any(|d| d.code == "E0002"));
        assert_eq!(recovered.program.statements.len(), 2);
    }
    checked_recovery("\"\\\nlet good=1;");
}

#[test]
fn recovery_is_bounded_and_exposes_truncation_without_claiming_validity() {
    for source in ["let bad=;".repeat(400), "β".repeat(400)] {
        let recovered = checked_recovery(&source);
        assert_eq!(recovered.diagnostics.len(), 100);
        assert!(recovered.diagnostics_truncated);
        assert!(!recovered.syntax_valid());
    }
    // Late lexical damage must not spend the parser's entire budget and hide
    // earlier syntax errors or every useful declaration outline.
    let mixed = format!("let bad=; fn good(){{}} {}", "@".repeat(150));
    let recovered = checked_recovery(&mixed);
    assert_eq!(recovered.diagnostics.len(), 100);
    assert_eq!(recovered.diagnostics[0].code, "E0104");
    assert_eq!(recovered.program.functions[0].name.text, "good");
    assert!(recovered.diagnostics_truncated);
    assert_eq!(
        parse_recovering(&" ".repeat(1_048_577)).unwrap_err().code,
        "E0004"
    );
}

#[test]
fn recovery_handles_eof_and_depth_failures_without_synthesizing_closing_tokens() {
    for source in [
        "fn f()->Int{return 1;".into(),
        "let x=(".into(),
        format!("{}let x=1;{}", "{".repeat(256), "}".repeat(256)),
        format!("let x:{}Int{}=1;", "List<".repeat(80), ">".repeat(80)),
    ] {
        let recovered = checked_recovery(&source);
        assert!(!recovered.syntax_valid());
        assert!(!recovered.diagnostics.is_empty());
        assert!(parse(&source).is_err());
    }
}

#[test]
fn recovery_collapses_repeated_missing_closer_diagnostics_without_fabricating_functions() {
    let source = format!("fn unfinished(){{{}", "{".repeat(32));
    let recovered = checked_recovery(&source);
    assert_eq!(recovered.diagnostics.len(), 1);
    assert_eq!(recovered.diagnostics[0].span.start, source.len());
    assert!(recovered.program.functions.is_empty());
    assert!(!recovered.diagnostics_truncated);
}

#[test]
fn generated_formatting_cases_preserve_independent_arithmetic_and_branch_results() {
    for n in -75i64..75 {
        let source = format!(
            "// case {n}\r\nfn f(x:Int)->Int{{if x<0{{return -x*2;}}else{{return x+1;}}}}let x={n}; print(f(x));"
        );
        let formatted = checked_format(&source);
        let expected = if n < 0 { -n * 2 } else { n + 1 };
        assert_eq!(
            compile(&formatted).unwrap().run().unwrap(),
            [expected.to_string()]
        );
    }
}

#[test]
fn source_mutation_corpus_preserves_recovery_ranges_and_formatter_invariants() {
    let source = "// β🙂\nfn f(xs:List<Int>)->Int{var n=0;while n<len(xs){n=n+1;}return n;} let xs:List<Int>=[1,2,3]; print(f(xs));";
    let positions: Vec<_> = source
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(source.len()))
        .collect();
    let mut cases = 0;
    for (index, &at) in positions.iter().enumerate() {
        for replacement in ["@", ";", "}", "[", "\"", "\n"] {
            let mutated = format!("{}{replacement}{}", &source[..at], &source[at..]);
            let recovered = checked_recovery(&mutated);
            if recovered.syntax_valid() {
                checked_format(&mutated);
            }
            cases += 1;
        }
        if let Some(&next) = positions.get(index + 1) {
            let mutated = format!("{}{}", &source[..at], &source[next..]);
            let recovered = checked_recovery(&mutated);
            if recovered.syntax_valid() {
                checked_format(&mutated);
            }
            cases += 1;
        }
    }
    assert!(cases >= 700);
}
