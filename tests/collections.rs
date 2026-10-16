use origin_lang::{
    builtins::{Intrinsic, TypeRule},
    compile,
    edit::{self, RenameRequest},
    parse,
    project::{self, ProjectRenameRequest},
    protocol,
    semantic::SymbolKind,
    syntax::Type,
};
use std::collections::{BTreeMap, BTreeSet};

fn run(source: &str) -> Vec<String> {
    compile(source).unwrap().run().unwrap()
}
fn check_error(source: &str) -> String {
    compile(source).unwrap_err().code
}
fn run_error(source: &str) -> String {
    compile(source).unwrap().run().unwrap_err().code
}

#[test]
fn data_project_parses_sorts_filters_and_preserves_original_values() {
    let p = project::load("examples/data/main.origin").unwrap();
    assert_eq!(
        p.run().unwrap(),
        [
            "[12, -3, 7, 12, 5, 0, 7]",
            "[-3, 0, 5, 7, 7, 12, 12]",
            "40",
            "[12, 7, 12, 5, 7]",
            "count=7; sum=40"
        ]
    );
}

#[test]
fn list_literal_types_and_empty_context_are_inferred_across_language_boundaries() {
    let source = "fn empty() -> List<Int> { return []; } fn take(xs: List<List<Text>>) -> Int { return len(xs); } let a: List<Int>=[]; let b=push([],3); let c=[[],[1,2]]; print(empty()); print(a); print(b); print(c); print(take([[], [\"x\"]])); print([] + [7]); print([9] + []);";
    assert_eq!(
        run(source),
        ["[]", "[]", "[3]", "[[], [1, 2]]", "2", "[7]", "[9]"]
    );
    assert_eq!(check_error("let a = [];"), "E0214");
    assert_eq!(check_error("print(len([]));"), "E0214");
    assert_eq!(check_error("let a:List<Int> = [true];"), "E0203");
    assert_eq!(check_error("let a = [1, false];"), "E0203");
    assert_eq!(check_error("let a = [[], [1], [false]];"), "E0203");
}

#[test]
fn nested_lists_support_value_copying_and_type_preserving_indexed_mutation() {
    assert_eq!(
        run(
            "var a = [[1,2],[3]]; var b = a; b[0][1] = 9; b[1] = [4,5]; print(a); print(b); print(a == [[1,2],[3]]); print(a != b);"
        ),
        ["[[1, 2], [3]]", "[[1, 9], [4, 5]]", "true", "true"]
    );
    assert_eq!(check_error("let xs = [1]; xs[0] = 2;"), "E0210");
    assert_eq!(check_error("var xs=[1]; xs[0]=false;"), "E0203");
    assert_eq!(check_error("fn f(xs:List<Int>) { xs[0]=2; }"), "E0210");
    assert_eq!(check_error("var t=\"abc\"; t[0]=\"x\";"), "E0213");
    assert_eq!(check_error("var xs=[1]; xs[false]=2;"), "E0203");
}

#[test]
fn list_arguments_returns_and_loop_locals_are_independent_owned_values() {
    assert_eq!(
        run(
            "fn changed(xs:List<Int>)->List<Int> { var ys=xs; ys[0]=9; return push(ys,3); } let a=[1,2]; let b=changed(a); print(a); print(b); var n=0; while n<3 { var local=[n]; local[0]=local[0]+10; print(local); n=n+1; }"
        ),
        ["[1, 2]", "[9, 2, 3]", "[10]", "[11]", "[12]"]
    );
}

#[test]
fn indexing_calls_parentheses_literals_and_postfix_precedence_are_defined() {
    assert_eq!(
        run(
            "fn f()->List<Int>{ return [4,5]; } print(f()[1]); print(([7,8])[0]); print([1,2,][1] * 3 + 1); print(-[4][0]); print(\"abc\"[1][0]);"
        ),
        ["5", "7", "7", "-4", "b"]
    );
    for source in ["[1][0] = 2;", "f()=2;", "(1+2)=3;"] {
        assert_eq!(parse(source).unwrap_err().code, "E0109");
    }
    for source in ["let a=[1,,2];", "let a=[1 2];", "let a=[1;"] {
        assert!(parse(source).is_err());
    }
}

#[test]
fn list_elements_indices_and_assignment_rhs_evaluate_once_left_to_right() {
    let source = "fn mark(n:Int)->Int { print(n); return n; } var xs=[[mark(1),mark(2)]]; xs[mark(0)][mark(1)] = mark(9); print(xs); print([mark(3),mark(4)][mark(0)]);";
    assert_eq!(
        run(source),
        ["1", "2", "0", "1", "9", "[[1, 9]]", "3", "4", "0", "3"]
    );
    assert_eq!(run_error("var xs=[[1]]; xs[99][1 / 0]=2;"), "E0310");
    assert_eq!(run_error("var xs=[1]; xs[-1]=1 / 0;"), "E0310");
}

#[test]
fn bounds_failures_are_checked_for_negative_empty_and_nested_indices() {
    for source in [
        "print([1][-1]);",
        "print([1][1]);",
        "let xs:List<Int>=[]; print(xs[0]);",
        "print([[1]][0][2]);",
        "var xs=[1]; xs[9]=0;",
        "print(\"🙂\"[1]);",
    ] {
        assert_eq!(run_error(source), "E0310", "{source}");
    }
    assert_eq!(check_error("print([1][false]);"), "E0203");
    assert_eq!(check_error("print(1[0]);"), "E0213");
    let c = compile("print(1); print([1][9]);").unwrap();
    assert_eq!(c.run().unwrap_err().code, "E0310");
}

#[test]
fn unicode_text_length_index_and_slice_count_scalar_values_not_bytes() {
    assert_eq!(
        run(
            "let t=\"Aβ🙂বাংলা\"; print(len(t)); print(t[1]); print(t[2]); print(slice(t,1,3)); print(slice(t,3,8)); print(slice(t,8,8));"
        ),
        ["8", "β", "🙂", "β🙂", "বাংলা", ""]
    );
    assert_eq!(
        run("print(len(\"e\\u0301\")); print(\"e\\u0301\"[1]);"),
        ["2", "\u{301}"]
    );
}

#[test]
fn slice_uses_half_open_checked_ranges_and_preserves_collection_type() {
    assert_eq!(
        run(
            "let a=[1,2,3]; print(slice(a,1,3)); print(slice(a,3,3)); print(a); var b=slice([[1],[2]],0,1); b[0][0]=9; print(b);"
        ),
        ["[2, 3]", "[]", "[1, 2, 3]", "[[9]]"]
    );
    for source in ["slice([1],1,0);", "slice([1],0,2);", "slice(\"β\",0,2);"] {
        assert_eq!(run_error(source), "E0311");
    }
    assert_eq!(run_error("slice([1],-1,0);"), "E0310");
    assert_eq!(check_error("slice(1,0,1);"), "E0215");
}

#[test]
fn push_and_concatenation_preserve_type_copying_and_empty_context() {
    assert_eq!(
        run(
            "let a=[1]; let b=push(a,2); print(a); print(b + [3]); print(push([],[] + [1])); let c:List<List<Int>>=push([],[]); print(c);"
        ),
        ["[1]", "[1, 2, 3]", "[[1]]", "[[]]"]
    );
    assert_eq!(check_error("push([1],false);"), "E0203");
    assert_eq!(check_error("push(1,2);"), "E0215");
    assert_eq!(check_error("print([1]+[true]);"), "E0203");
}

#[test]
fn range_handles_empty_negative_and_extreme_endpoints_without_overflow() {
    assert_eq!(
        run(
            "print(range(-2,3)); print(range(3,3)); print(range(4,2)); print(range(9223372036854775806,9223372036854775807)); print(range(-9223372036854775807-1,-9223372036854775806));"
        ),
        [
            "[-2, -1, 0, 1, 2]",
            "[]",
            "[]",
            "[9223372036854775806]",
            "[-9223372036854775808, -9223372036854775807]"
        ]
    );
    assert_eq!(
        run_error("range(-9223372036854775807-1,9223372036854775807);"),
        "E0312"
    );
}

#[test]
fn split_join_trim_and_parse_int_express_actual_text_data_processing() {
    assert_eq!(
        run(
            "let parts=split(\"a,,β,\",\",\"); print(parts); print(join(parts,\"|\")); print(join([],\",\")); print(trim(\" \\tβ\\n\")); print(parse_int(trim(\" -42 \"))); print(parse_int(\"+007\")); print(split(\"🙂x🙂\",\"🙂\"));"
        ),
        [
            "[\"a\", \"\", \"β\", \"\"]",
            "a||β|",
            "",
            "β",
            "-42",
            "7",
            "[\"\", \"x\", \"\"]"
        ]
    );
    assert_eq!(run_error("split(\"abc\",\"\");"), "E0314");
    for value in [
        "",
        " 1",
        "1 ",
        "1.2",
        "0x10",
        "１２",
        "9223372036854775808",
        "-9223372036854775809",
    ] {
        let source = format!("parse_int({});", serde_json::to_string(value).unwrap());
        assert_eq!(run_error(&source), "E0315");
    }
    assert_eq!(
        run("print(parse_int(\"-9223372036854775808\"));"),
        ["-9223372036854775808"]
    );
}

#[test]
fn collection_formatting_is_deterministic_and_escapes_nested_text() {
    assert_eq!(
        run(
            "print([\"line\\nnext\",\"quote\\\"\",\"\\u0000\"]); print([[true,false],[]]); print(to_text([1,2])); print(to_text(\"raw\\ntext\"));"
        ),
        [
            "[\"line\\nnext\", \"quote\\\"\", \"\\u0000\"]",
            "[[true, false], []]",
            "[1, 2]",
            "raw\ntext"
        ]
    );
    assert_eq!(check_error("fn f() {} print([f()]);"), "E0209");
    assert_eq!(check_error("fn f() {} print([f()] == [f()]);"), "E0203");
    assert_eq!(run("fn f() {} let xs=[f()]; print(len(xs));"), ["1"]);
}

#[test]
fn every_public_intrinsic_checks_arity_types_and_has_machine_readable_contracts() {
    let c = compile("let xs=range(0,2); print(xs);").unwrap();
    for intrinsic in Intrinsic::ALL {
        if intrinsic.host_private() {
            continue;
        }
        let symbol = c
            .semantic()
            .symbols
            .iter()
            .find(|s| s.name == intrinsic.name())
            .unwrap();
        assert_eq!(symbol.kind, SymbolKind::Builtin);
        let contract = symbol.builtin.as_ref().unwrap();
        assert_eq!(contract.intrinsic, *intrinsic);
        match &contract.result {
            TypeRule::Exact(t) => assert_eq!(symbol.ty.as_ref(), Some(t)),
            _ => assert!(symbol.ty.is_none()),
        }
        assert_eq!(check_error(&format!("{}();", intrinsic.name())), "E0208");
        assert_eq!(
            check_error(&format!("let {}=1;", intrinsic.name())),
            "E0201"
        );
    }
    for source in [
        "join([1],\",\");",
        "parse_int(1);",
        "trim(true);",
        "range(false,1);",
        "assert(1);",
    ] {
        assert_eq!(check_error(source), "E0203");
    }
    assert_eq!(check_error("len(1);"), "E0215");
    assert_eq!(run("assert(true); print(1);"), ["1"]);
    assert_eq!(run_error("assert(false);"), "E0316");
}

#[test]
fn successful_token_roundtrip_retains_generic_close_and_index_punctuation() {
    let source = "// বাংলা\r\nvar xs:List<List<Int>>=[[],[1,2,]]; xs[0]=[]; print(xs[1][0]>=1);\r\n";
    let parsed = parse(source).unwrap();
    let reconstructed: String = parsed
        .tokens
        .iter()
        .map(|t| &source[t.span.start..t.span.end])
        .collect();
    assert_eq!(reconstructed, source);
    assert_eq!(run(source), ["true"]);
}

#[test]
fn explicit_inferred_type_and_syntax_depth_are_bounded() {
    let valid = format!(
        "let xs:{}Int{}={};",
        "List<".repeat(32),
        ">".repeat(32),
        "[]"
    );
    assert!(compile(&valid).is_ok());
    let invalid = format!("let xs:{}Int{}=[];", "List<".repeat(33), ">".repeat(33));
    assert_eq!(parse(&invalid).unwrap_err().code, "E0108");
    let literal = format!("let xs={}[1]{};", "[".repeat(32), "]".repeat(32));
    assert_eq!(check_error(&literal), "E0217");
    let deep = format!("print({}1{});", "[".repeat(300), "]".repeat(300));
    assert_eq!(parse(&deep).unwrap_err().code, "E0102");
}

#[test]
fn list_count_weight_and_value_work_limits_fail_without_host_allocation_explosion() {
    assert_eq!(run_error("push(range(0,65536),1);"), "E0312");
    assert_eq!(run_error("var a=range(0,65536); a=a+a;"), "E0312");
    assert_eq!(
        run_error("let a=range(0,65536); var n=0; while n<40 { let copy=a; n=n+1; }"),
        "E0313"
    );
    let grow = "var text=\"x\"; var n=0; while n<19 { text=text+text; n=n+1; }";
    assert_eq!(
        run_error(&format!(
            "{grow} var data:List<List<Text>>=[[],[text,text,text,text,text]]; data[0]=[text,text,text,text];"
        )),
        "E0312"
    );
    assert_eq!(
        run_error(&format!("{grow} join([text,text],\"x\");")),
        "E0303"
    );
    assert_eq!(run_error(&format!("{grow} print([text,text]);")), "E0303");
}

#[test]
fn named_nested_index_reads_and_length_do_not_copy_unobserved_ancestors() {
    assert_eq!(
        run(
            "let rows=[range(0,65536)]; var i=0; while i<200 { assert(len(rows[0])==65536); assert(rows[0][65535]==65535); i=i+1; } print(i);"
        ),
        ["200"]
    );
}

#[test]
fn indexed_write_and_builtin_reference_metadata_resolve_with_concrete_types() {
    let c =
        compile("var xs:List<List<Int>>=[[],[1]]; xs[0]=push(xs[0],2); print(xs[0][0]);").unwrap();
    let xs = c
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "xs")
        .unwrap();
    assert_eq!(
        xs.ty,
        Some(Type::List(Box::new(Type::List(Box::new(Type::Int)))))
    );
    let roles: BTreeSet<_> = c
        .semantic()
        .references
        .iter()
        .filter(|r| r.symbol_id == xs.id)
        .map(|r| r.role.as_str())
        .collect();
    assert_eq!(roles, BTreeSet::from(["read", "write"]));
    let ids: BTreeSet<_> = c.semantic().symbols.iter().map(|s| s.id.as_str()).collect();
    assert!(
        c.semantic()
            .references
            .iter()
            .all(|r| ids.contains(r.symbol_id.as_str()))
    );
    assert!(
        c.semantic()
            .expressions
            .iter()
            .any(|e| e.ty == Type::List(Box::new(Type::Int)))
    );
}

#[test]
fn rename_updates_indexed_roots_and_indices_without_touching_unrelated_names() {
    let source = "// xs stays\nvar xs=[1,2]; let index=0; xs[index]=xs[1]; print(xs);";
    let c = compile(source).unwrap();
    let id = c
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "xs")
        .unwrap()
        .id
        .clone();
    let preview = edit::rename(
        &c,
        &RenameRequest {
            schema_version: protocol::RENAME_SCHEMA.into(),
            expected_source: source.into(),
            symbol_id: id,
            new_name: "numbers".into(),
        },
    )
    .unwrap();
    assert_eq!(preview.edits.len(), 4);
    assert!(preview.new_source.starts_with("// xs stays"));
    assert_eq!(
        compile(&preview.new_source).unwrap().run().unwrap(),
        c.run().unwrap()
    );
    let c = compile(&preview.new_source).unwrap();
    let id = c
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "index")
        .unwrap()
        .id
        .clone();
    assert_eq!(
        edit::rename(
            &c,
            &RenameRequest {
                schema_version: protocol::RENAME_SCHEMA.into(),
                expected_source: preview.new_source,
                symbol_id: id,
                new_name: "position".into()
            }
        )
        .unwrap()
        .edits
        .len(),
        2
    );
}

#[test]
fn project_collection_rename_rechecks_signatures_and_builtin_bindings_across_files() {
    let p = project::load("examples/data/main.origin").unwrap();
    let symbol = p.modules()["stats.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "sorted")
        .unwrap();
    let mut request = ProjectRenameRequest {
        schema_version: "origin.project-rename/0.1".into(),
        expected_sources: p.sources(),
        symbol_id: symbol.id.clone(),
        new_name: "ordered_copy".into(),
    };
    assert_eq!(
        project::rename(&p, &request).unwrap_err().diagnostic.code,
        "E0400"
    );
    request.schema_version = protocol::PROJECT_RENAME_SCHEMA.into();
    let preview = project::rename(&p, &request).unwrap();
    assert_eq!(
        project::compile_project(p.entry(), &preview.new_sources)
            .unwrap()
            .run()
            .unwrap(),
        p.run().unwrap()
    );
    assert_eq!(preview.edits.len(), 2);
    let mut stale = RenameRequest {
        schema_version: "origin.rename/0.2".into(),
        expected_source: "let x=1;".into(),
        symbol_id: "s4".into(),
        new_name: "y".into(),
    };
    assert_eq!(
        edit::rename(&compile("let x=1;").unwrap(), &stale)
            .unwrap_err()
            .code,
        "E0400"
    );
    stale.schema_version = protocol::RENAME_SCHEMA.into();
    assert!(edit::rename(&compile("let x=1;").unwrap(), &stale).is_ok());
    assert!(
        project::compile_project(
            "main.origin",
            &BTreeMap::from([
                ("main.origin".into(), "import \"lib.origin\" as len;".into()),
                ("lib.origin".into(), String::new())
            ])
        )
        .is_err()
    );
}

#[test]
fn generated_origin_sort_and_sum_match_independent_host_algorithms() {
    let library = std::fs::read_to_string("examples/data/stats.origin").unwrap();
    let mut seed = 0x4f52_4947_494eu64;
    for case in 0..240 {
        let count = case % 11;
        let mut values = Vec::new();
        for _ in 0..count {
            seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
            values.push(((seed >> 32) % 41) as i64 - 20);
        }
        let literal = serde_json::to_string(&values).unwrap();
        let entry = format!(
            "import \"stats.origin\" as stats; let values:List<Int>={literal}; print(stats.sorted(values)); print(stats.sum(values)); print(values);"
        );
        let p = project::compile_project(
            "main.origin",
            &BTreeMap::from([
                ("main.origin".into(), entry),
                ("stats.origin".into(), library.clone()),
            ]),
        )
        .unwrap();
        let mut sorted = values.clone();
        sorted.sort();
        let expected = vec![
            format!("{sorted:?}"),
            values.iter().sum::<i64>().to_string(),
            format!("{values:?}"),
        ];
        assert_eq!(p.run().unwrap(), expected, "generated case {case}");
    }
}

#[test]
fn generated_nested_index_updates_and_copies_match_independent_host_vectors() {
    let mut seed = 0x0050_4f53_5446_4958u64;
    for case in 0..300 {
        let mut values = vec![vec![0i64; 3]; 2];
        for row in &mut values {
            for cell in row {
                seed = seed
                    .wrapping_mul(2862933555777941757)
                    .wrapping_add(3037000493);
                *cell = ((seed >> 32) % 201) as i64 - 100;
            }
        }
        let row = case % 2;
        let column = (case / 2) % 3;
        let change = case as i64 - 150;
        let source = format!(
            "let original={}; var changed=original; changed[{row}][{column}]={change}; print(original); print(changed); print(changed[{row}][{column}]);",
            serde_json::to_string(&values).unwrap()
        );
        let before = format!("{values:?}");
        values[row][column] = change;
        assert_eq!(
            run(&source),
            [before, format!("{values:?}"), change.to_string()],
            "generated case {case}"
        );
    }
}
