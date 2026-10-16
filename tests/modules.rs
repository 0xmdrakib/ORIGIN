use origin_lang::{
    compile, parse,
    project::{self, ProjectCompilation, ProjectRenameRequest},
    protocol,
};
use std::collections::{BTreeMap, BTreeSet};

fn sources(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(p, s)| (p.to_string(), s.to_string()))
        .collect()
}
fn project(files: &[(&str, &str)]) -> ProjectCompilation {
    project::compile_project("main.origin", &sources(files)).unwrap()
}
fn code(files: &[(&str, &str)]) -> (String, String) {
    let error = project::compile_project("main.origin", &sources(files)).unwrap_err();
    (error.path, error.diagnostic.code)
}
fn rename(
    p: &ProjectCompilation,
    file: &str,
    name: &str,
    new_name: &str,
) -> project::ProjectRenamePreview {
    let symbol = p.modules()[file]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == name)
        .unwrap();
    project::rename(
        p,
        &ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: p.sources(),
            symbol_id: symbol.id.clone(),
            new_name: new_name.into(),
        },
    )
    .unwrap()
}

#[test]
fn three_file_example_runs_with_nested_relative_imports() {
    let p = project::load("examples/project/main.origin").unwrap();
    assert_eq!(p.modules().len(), 3);
    assert_eq!(p.run().unwrap(), ["3628800", "21", "true"]);
}

#[test]
fn namespaces_and_direct_recursive_calls_are_module_local() {
    let p = project(&[
        (
            "main.origin",
            "import \"a.origin\" as a; import \"b.origin\" as b; print(a.f(4)); print(b.f(4));",
        ),
        (
            "a.origin",
            "fn f(n: Int) -> Int { if n == 0 { return 0; } return 1 + f(n - 1); }",
        ),
        (
            "b.origin",
            "fn f(n: Int) -> Int { if n == 0 { return 0; } return 2 + f(n - 1); }",
        ),
    ]);
    assert_eq!(p.run().unwrap(), ["4", "8"]);
}

#[test]
fn cyclic_imports_support_checked_mutual_recursion_without_initialization() {
    let p = project(&[
        (
            "main.origin",
            "import \"even.origin\" as e; print(e.even(20)); print(e.even(19));",
        ),
        (
            "even.origin",
            "import \"odd.origin\" as o; fn even(n: Int) -> Bool { if n == 0 { return true; } return o.odd(n - 1); }",
        ),
        (
            "odd.origin",
            "import \"even.origin\" as e; fn odd(n: Int) -> Bool { if n == 0 { return false; } return e.even(n - 1); }",
        ),
    ]);
    assert_eq!(p.run().unwrap(), ["true", "false"]);
}

#[test]
fn imported_script_effects_are_rejected_and_entry_script_runs_once_in_cycle() {
    assert_eq!(
        code(&[
            ("main.origin", "import \"a.origin\" as a;"),
            ("a.origin", "print(1);")
        ]),
        ("a.origin".into(), "E0505".into())
    );
    let p = project(&[
        (
            "main.origin",
            "import \"a.origin\" as a; fn value() -> Int { return 7; } print(a.f());",
        ),
        (
            "a.origin",
            "import \"main.origin\" as root; fn f() -> Int { return root.value(); }",
        ),
    ]);
    assert_eq!(p.run().unwrap(), ["7"]);
}

#[test]
fn imported_type_and_parse_errors_keep_the_correct_file_and_range() {
    let data = sources(&[
        ("main.origin", "import \"a.origin\" as a;"),
        ("a.origin", "fn f() -> Int { return \"wrong\"; }"),
    ]);
    let e = project::compile_project("main.origin", &data).unwrap_err();
    assert_eq!(e.path, "a.origin");
    assert_eq!(e.diagnostic.code, "E0203");
    assert_eq!(
        &e.source[e.diagnostic.span.start..e.diagnostic.span.end],
        "\"wrong\""
    );
    assert_eq!(
        code(&[
            ("main.origin", "import \"a.origin\" as a;"),
            ("a.origin", "fn f( {")
        ])
        .0,
        "a.origin"
    );
}

#[test]
fn caller_argument_errors_and_callee_runtime_errors_are_attributed_separately() {
    assert_eq!(
        code(&[
            ("main.origin", "import \"a.origin\" as a; a.f(false);"),
            ("a.origin", "fn f(n: Int) -> Int { return 9 / n; }")
        ]),
        ("main.origin".into(), "E0203".into())
    );
    let p = project(&[
        ("main.origin", "import \"a.origin\" as a; print(a.f(0));"),
        ("a.origin", "fn f(n: Int) -> Int { return 9 / n; }"),
    ]);
    let e = p.run().unwrap_err();
    assert_eq!(e.path, "a.origin");
    assert_eq!(e.diagnostic.code, "E0304");
    assert_eq!(
        &e.source[e.diagnostic.span.start..e.diagnostic.span.end],
        "n"
    );
}

#[test]
fn module_calls_preserve_evaluation_order_and_short_circuit_effects() {
    let p = project(&[
        (
            "main.origin",
            "import \"a.origin\" as a; print(false && a.effect(1)); print(a.add(a.value(2), a.value(3)));",
        ),
        (
            "a.origin",
            "fn effect(n: Int) -> Bool { print(n); return true; } fn value(n: Int) -> Int { print(n); return n; } fn add(a: Int, b: Int) -> Int { return a + b; }",
        ),
    ]);
    assert_eq!(p.run().unwrap(), ["false", "2", "3", "5"]);
}

#[test]
fn snapshot_is_deterministic_and_every_reference_resolves_with_file_local_ranges() {
    let data = sources(&[
        ("main.origin", "import \"a.origin\" as a; print(a.f(3));"),
        (
            "a.origin",
            "fn f(n: Int) -> Int { var x = n; x = x + 1; return x; }",
        ),
    ]);
    let p = project::compile_project("main.origin", &data).unwrap();
    assert_eq!(
        p.inspect(),
        project::compile_project("main.origin", &data)
            .unwrap()
            .inspect()
    );
    let ids: BTreeSet<_> = p
        .modules()
        .values()
        .flat_map(|m| m.semantic().symbols.iter().map(|s| s.id.as_str()))
        .collect();
    for (path, module) in p.modules() {
        assert_eq!(
            module.semantic().schema_version,
            protocol::PROJECT_SEMANTIC_SCHEMA
        );
        let source = &module.syntax().source;
        let reconstructed: String = module
            .syntax()
            .tokens
            .iter()
            .map(|t| &source[t.span.start..t.span.end])
            .collect();
        assert_eq!(&reconstructed, source);
        for symbol in &module.semantic().symbols {
            assert!(symbol.id.starts_with(path) || symbol.id.starts_with("builtin:"));
            assert!(symbol.declaration.end <= source.len());
        }
        for reference in &module.semantic().references {
            assert!(ids.contains(reference.symbol_id.as_str()));
            assert!(reference.span.end <= source.len());
        }
    }
    let view = p.inspect();
    assert_eq!(view["schema_version"], protocol::PROJECT_SCHEMA);
    assert_eq!(view["dependencies"].as_array().unwrap().len(), 1);
    assert!(
        view["modules"]
            .as_array()
            .unwrap()
            .iter()
            .any(|m| m["module_references"].as_array().unwrap().len() == 1)
    );
}

#[test]
fn qualified_call_ast_preserves_alias_member_and_comment_ranges() {
    let source = "import \"a.origin\" as a; print(a // alias\r\n . // dot\r\n f(2));";
    let p = project(&[
        ("main.origin", source),
        ("a.origin", "fn f(n: Int) -> Int { return n; }"),
    ]);
    assert_eq!(p.run().unwrap(), ["2"]);
    let view = p.inspect();
    let main = view["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["path"] == "main.origin")
        .unwrap();
    let r = &main["module_references"][0]["span"];
    assert_eq!(
        &source[r["start"].as_u64().unwrap() as usize..r["end"].as_u64().unwrap() as usize],
        "a"
    );
    assert_eq!(
        parse(source).unwrap().schema_version,
        protocol::SYNTAX_SCHEMA
    );
    assert_eq!(compile(source).unwrap_err().code, "E0500");
    assert!(parse("a.f;").is_ok());
    assert!(origin_lang::compile("a.f;").is_err());
    assert!(parse("a.b.c();").is_err());
}

#[test]
fn imports_are_explicit_and_aliases_cannot_be_shadowed() {
    let library = ("a.origin", "fn f(n: Int) -> Int { return n; }");
    for main in [
        "import \"a.origin\" as a; import \"a.origin\" as a;",
        "import \"a.origin\" as print;",
    ] {
        assert_eq!(code(&[("main.origin", main), library]).1, "E0504");
    }
    for main in [
        "import \"a.origin\" as a; let a = 1;",
        "import \"a.origin\" as a; fn a() {}",
        "import \"a.origin\" as a; fn f(a: Int) {}",
    ] {
        assert_eq!(code(&[("main.origin", main), library]).1, "E0201");
    }
    assert_eq!(
        code(&[("main.origin", "import \"a.origin\" as a; f(1);"), library]).1,
        "E0207"
    );
    assert_eq!(
        code(&[
            ("main.origin", "import \"a.origin\" as a; a.print(1);"),
            library
        ])
        .1,
        "E0207"
    );
    assert_eq!(
        code(&[
            ("main.origin", "import \"a.origin\" as a; missing.f(1);"),
            library
        ])
        .1,
        "E0207"
    );
}

#[test]
fn modules_do_not_implicitly_reexport_dependencies_or_capture_script_values() {
    assert_eq!(
        code(&[
            ("main.origin", "import \"a.origin\" as a; a.f();"),
            ("a.origin", "import \"b.origin\" as b;"),
            ("b.origin", "fn f() {}")
        ])
        .1,
        "E0207"
    );
    assert_eq!(
        code(&[
            ("main.origin", "import \"a.origin\" as a; let secret = 9;"),
            ("a.origin", "fn f() -> Int { return secret; }")
        ]),
        ("a.origin".into(), "E0206".into())
    );
}

#[test]
fn paths_are_bounded_normalized_and_portable() {
    for path in [
        "../a.origin",
        "/a.origin",
        "C:/a.origin",
        "a\\b.origin",
        "a.txt",
        "a//b.origin",
        "a\u{0}.origin",
    ] {
        let main = format!("import {} as a;", serde_json::to_string(path).unwrap());
        assert_eq!(code(&[("main.origin", &main)]).1, "E0501", "{path}");
    }
    assert_eq!(
        code(&[("main.origin", "import \"missing.origin\" as a;")]),
        ("main.origin".into(), "E0503".into())
    );
    assert_eq!(
        code(&[
            (
                "main.origin",
                "import \"a.origin\" as a; import \"A.origin\" as b;"
            ),
            ("a.origin", ""),
            ("A.origin", "")
        ])
        .1,
        "E0501"
    );
    assert_eq!(
        project::compile_project("./main.origin", &sources(&[("main.origin", "")]))
            .unwrap_err()
            .diagnostic
            .code,
        "E0501"
    );
}

#[test]
fn alias_paths_to_the_same_normalized_module_do_not_duplicate_compilation() {
    let p = project(&[
        (
            "main.origin",
            "import \"./a.origin\" as a; import \"sub/../a.origin\" as b; print(a.f() + b.f());",
        ),
        ("a.origin", "fn f() -> Int { return 4; }"),
    ]);
    assert_eq!(p.modules().len(), 2);
    assert_eq!(p.run().unwrap(), ["8"]);
}

#[test]
fn cross_module_recursion_and_infinite_loops_keep_shared_execution_limits() {
    let p = project(&[
        ("main.origin", "import \"a.origin\" as a; a.f();"),
        ("a.origin", "import \"b.origin\" as b; fn f() { b.f(); }"),
        ("b.origin", "import \"a.origin\" as a; fn f() { a.f(); }"),
    ]);
    assert_eq!(p.run().unwrap_err().diagnostic.code, "E0301");
    let p = project(&[
        ("main.origin", "import \"a.origin\" as a; a.f();"),
        ("a.origin", "fn f() { while true {} }"),
    ]);
    let error = p.run().unwrap_err();
    assert_eq!(error.path, "a.origin");
    assert_eq!(error.diagnostic.code, "E0300");
}

#[test]
fn module_count_import_depth_and_aggregate_source_limits_are_enforced() {
    let mut data = BTreeMap::new();
    let mut main = String::new();
    for n in 0..64 {
        let path = format!("m{n}.origin");
        main += &format!("import \"{path}\" as m{n};");
        data.insert(path, String::new());
    }
    data.insert("main.origin".into(), main);
    assert_eq!(
        project::compile_project("main.origin", &data)
            .unwrap_err()
            .diagnostic
            .code,
        "E0507"
    );
    let mut data = BTreeMap::new();
    for n in 0..35 {
        data.insert(
            format!("m{n}.origin"),
            if n == 34 {
                String::new()
            } else {
                format!("import \"m{}.origin\" as next;", n + 1)
            },
        );
    }
    assert_eq!(
        project::compile_project("m0.origin", &data)
            .unwrap_err()
            .diagnostic
            .code,
        "E0507"
    );
    let mut data = BTreeMap::new();
    let mut main = String::new();
    for n in 0..5 {
        let path = format!("m{n}.origin");
        main += &format!("import \"{path}\" as m{n};");
        data.insert(path, " ".repeat(900_000));
    }
    data.insert("main.origin".into(), main);
    assert_eq!(
        project::compile_project("main.origin", &data)
            .unwrap_err()
            .diagnostic
            .code,
        "E0507"
    );
}

#[test]
fn function_rename_updates_all_aliases_recursive_calls_and_cross_file_users() {
    let p = project(&[
        (
            "main.origin",
            "import \"a.origin\" as a; import \"a.origin\" as b; print(a.f(3)); print(b.f(2));",
        ),
        (
            "a.origin",
            "// f is preserved in comments\nfn f(n: Int) -> Int { if n == 0 { return 0; } return 1 + f(n - 1); }",
        ),
    ]);
    let preview = rename(&p, "a.origin", "f", "count_steps");
    assert_eq!(preview.edits.len(), 4);
    assert_eq!(
        preview.schema_version,
        protocol::PROJECT_RENAME_PREVIEW_SCHEMA
    );
    assert!(preview.new_sources["a.origin"].contains("// f is preserved"));
    assert!(preview.new_sources["main.origin"].contains("b.count_steps(2)"));
    let updated = project::compile_project(p.entry(), &preview.new_sources).unwrap();
    assert_eq!(p.run().unwrap(), updated.run().unwrap());
    assert_eq!(p.sources(), preview.base_sources);
}

#[test]
fn same_named_unrelated_functions_and_locals_are_not_renamed() {
    let p = project(&[
        (
            "main.origin",
            "import \"a.origin\" as a; import \"b.origin\" as b; print(a.f()); print(b.f());",
        ),
        (
            "a.origin",
            "fn f() -> Int { var value = 1; value = value + 1; return value; }",
        ),
        ("b.origin", "fn f() -> Int { return 3; }"),
    ]);
    let preview = rename(&p, "a.origin", "f", "g");
    assert_eq!(preview.new_sources["b.origin"], p.sources()["b.origin"]);
    assert!(preview.new_sources["main.origin"].contains("b.f()"));
    let preview = rename(&p, "a.origin", "value", "x");
    assert_eq!(preview.edits.len(), 4);
    assert_eq!(
        preview.new_sources["main.origin"],
        p.sources()["main.origin"]
    );
    assert_eq!(
        project::compile_project(p.entry(), &preview.new_sources)
            .unwrap()
            .run()
            .unwrap(),
        ["2", "3"]
    );
}

#[test]
fn project_rename_rejects_stale_dependency_extra_missing_source_and_bad_requests() {
    let p = project(&[
        ("main.origin", "import \"a.origin\" as a; a.f();"),
        ("a.origin", "fn f() {}"),
    ]);
    let id = p.modules()["a.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "f")
        .unwrap()
        .id
        .clone();
    let request = || ProjectRenameRequest {
        schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
        expected_sources: p.sources(),
        symbol_id: id.clone(),
        new_name: "g".into(),
    };
    for mode in 0..3 {
        let mut r = request();
        match mode {
            0 => {
                r.expected_sources.get_mut("a.origin").unwrap().push(' ');
            }
            1 => {
                r.expected_sources.remove("a.origin");
            }
            _ => {
                r.expected_sources
                    .insert("extra.origin".into(), String::new());
            }
        }
        assert_eq!(
            project::rename(&p, &r).unwrap_err().diagnostic.code,
            "E0401"
        );
    }
    for name in ["import", "as", "var", "a.b", ""] {
        let mut r = request();
        r.new_name = name.into();
        assert_eq!(
            project::rename(&p, &r).unwrap_err().diagnostic.code,
            "E0404"
        );
    }
    let mut r = request();
    r.schema_version = "origin.project-rename/9".into();
    assert_eq!(
        project::rename(&p, &r).unwrap_err().diagnostic.code,
        "E0400"
    );
    let mut r = request();
    r.symbol_id = "builtin:print".into();
    assert_eq!(
        project::rename(&p, &r).unwrap_err().diagnostic.code,
        "E0403"
    );
    let mut r = request();
    r.symbol_id = "absent".into();
    assert_eq!(
        project::rename(&p, &r).unwrap_err().diagnostic.code,
        "E0402"
    );
    let mut r = request();
    r.new_name = "f".into();
    assert_eq!(project::rename(&p, &r).unwrap().new_sources, p.sources());
}

#[test]
fn project_rename_rejects_function_and_import_alias_conflicts() {
    let p = project(&[
        ("main.origin", "import \"a.origin\" as a; a.f();"),
        ("a.origin", "import \"b.origin\" as b; fn f() {} fn g() {}"),
        ("b.origin", ""),
    ]);
    let id = p.modules()["a.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "f")
        .unwrap()
        .id
        .clone();
    for name in ["g", "b"] {
        let r = ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: p.sources(),
            symbol_id: id.clone(),
            new_name: name.into(),
        };
        assert_eq!(
            project::rename(&p, &r).unwrap_err().diagnostic.code,
            "E0405"
        );
    }
}

#[test]
fn unicode_crlf_sources_keep_byte_ranges_through_longer_and_shorter_project_renames() {
    let p = project(&[
        (
            "main.origin",
            "// বাংলা\r\nimport \"a.origin\" as a; print(a.f(3));\r\n",
        ),
        ("a.origin", "// λ\r\nfn f(n: Int) -> Int { return n; }\r\n"),
    ]);
    for name in ["long_function_name", "q"] {
        let preview = rename(&p, "a.origin", "f", name);
        assert!(preview.new_sources["main.origin"].starts_with("// বাংলা\r\n"));
        assert!(preview.new_sources["a.origin"].ends_with("\r\n"));
        assert_eq!(
            project::compile_project(p.entry(), &preview.new_sources)
                .unwrap()
                .run()
                .unwrap(),
            ["3"]
        );
    }
}

#[test]
fn rename_growth_is_preflighted_before_replacement_text_is_duplicated() {
    let source = format!("let x = 1; {}", "print(x);".repeat(5000));
    let c = compile(&source).unwrap();
    let r = origin_lang::edit::RenameRequest {
        schema_version: protocol::RENAME_SCHEMA.into(),
        expected_source: source.clone(),
        symbol_id: "s4".into(),
        new_name: "a".repeat(256),
    };
    assert_eq!(origin_lang::edit::rename(&c, &r).unwrap_err().code, "E0405");
    let source = format!("fn f() {{}} {}", "f();".repeat(5000));
    let p = project(&[("main.origin", &source)]);
    let r = ProjectRenameRequest {
        schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
        expected_sources: p.sources(),
        symbol_id: "main.origin#s3".into(),
        new_name: "a".repeat(256),
    };
    assert_eq!(
        project::rename(&p, &r).unwrap_err().diagnostic.code,
        "E0405"
    );
    let mut data: BTreeMap<String, String> =
        BTreeMap::from([("main.origin".into(), "fn f() {}".into())]);
    for n in 0..15 {
        data.get_mut("main.origin")
            .unwrap()
            .push_str(&format!("import \"m{n}.origin\" as m{n};"));
        data.insert(
            format!("m{n}.origin"),
            format!(
                "import \"main.origin\" as root; fn caller() {{{}}}",
                "root.f();".repeat(1200)
            ),
        );
    }
    let p = project::compile_project("main.origin", &data).unwrap();
    let r = ProjectRenameRequest {
        schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
        expected_sources: p.sources(),
        symbol_id: "main.origin#s3".into(),
        new_name: "a".repeat(256),
    };
    assert_eq!(
        project::rename(&p, &r).unwrap_err().diagnostic.code,
        "E0405"
    );
}

#[test]
fn many_aliases_share_export_interfaces_without_export_cartesian_expansion() {
    let mut library = String::new();
    let mut main = String::new();
    for n in 0..500 {
        library.push_str(&format!(
            "fn f{n}(xs:List<List<Int>>)->List<List<Int>> {{ return xs; }}"
        ));
    }
    for n in 0..1000 {
        main.push_str(&format!("import \"lib.origin\" as alias{n};"));
    }
    main.push_str("print(alias999.f499([[],[1]]));");
    let p = project::compile_project(
        "main.origin",
        &BTreeMap::from([("main.origin".into(), main), ("lib.origin".into(), library)]),
    )
    .unwrap();
    assert_eq!(p.modules().len(), 2);
    assert_eq!(p.modules()["main.origin"].imports().len(), 1000);
    assert_eq!(p.run().unwrap(), ["[[], [1]]"]);
    // External signatures are lookup entries only; imported declarations stay
    // in the owning file even when a caller has many aliases to the same file.
    assert!(
        p.modules()["main.origin"]
            .semantic()
            .symbols
            .iter()
            .all(|s| s.kind == origin_lang::semantic::SymbolKind::Builtin)
    );
    assert_eq!(
        p.modules()["main.origin"]
            .semantic()
            .references
            .iter()
            .filter(|r| r.symbol_id.starts_with("lib.origin#"))
            .count(),
        1
    );
}
