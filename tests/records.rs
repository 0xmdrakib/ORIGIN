use origin_lang::semantic::SymbolKind;
use origin_lang::{compile, edit, format::format, parse, parse_recovering, project, protocol};
use std::collections::BTreeMap;

fn run(source: &str) -> Vec<String> {
    compile(source).unwrap().run().unwrap()
}
fn error(source: &str) -> String {
    compile(source).unwrap_err().code
}

#[test]
fn records_have_named_fields_nominal_identity_and_value_copy_semantics() {
    let source = "record Person{name:Text,age:Int} let a=Person(age:20,name:\"A\"); var b=a; b.age=21; print(a); print(b); print(a==Person(name:\"A\",age:20));";
    assert_eq!(
        run(source),
        ["{age: 20, name: \"A\"}", "{age: 21, name: \"A\"}", "true"]
    );
    assert_eq!(
        error("record A{x:Int} record B{x:Int} let a:A=B(x:1);"),
        "E0203"
    );
    assert_eq!(error("record A{} record B{} print(A()==B());"), "E0203");
}

#[test]
fn mixed_field_and_index_updates_preserve_nested_copies() {
    assert_eq!(
        run(
            "record Row{values:List<Int>} record Table{rows:List<Row>} let a=Table(rows:[Row(values:[1,2])]); var b=a; b.rows[0].values[1]=9; print(a.rows[0].values); print(b.rows[0].values);"
        ),
        ["[1, 2]", "[1, 9]"]
    );
    assert_eq!(error("record R{x:Int} let r=R(x:1);r.x=2;"), "E0210");
    assert_eq!(error("record R{x:Int} var r=R(x:1);r.x=false;"), "E0203");
}

#[test]
fn record_signatures_forward_definitions_recursive_types_and_empty_context_work() {
    assert_eq!(
        run(
            "record Node{children:List<Node>} fn root()->Node{return Node(children:[]);} let n=root(); print(n); print(n==root());"
        ),
        ["{children: []}", "true"]
    );
    assert_eq!(
        run(
            "fn f(x:Later)->Later{return x;} record Later{values:List<Int>} print(f(Later(values:[])));"
        ),
        ["{values: []}"]
    );
    assert_eq!(run("record Empty{} let e:Empty=Empty(); print(e);"), ["{}"]);
    assert_eq!(error("record R{x:Missing}"), "E0220");
}

#[test]
fn constructor_field_sets_and_field_access_are_checked_statically() {
    for (source, code) in [
        ("record R{x:Int} print(R());", "E0223"),
        ("record R{x:Int} print(R(1));", "E0224"),
        ("record R{x:Int} print(R(x:1,x:2));", "E0222"),
        ("record R{x:Int} print(R(z:1));", "E0221"),
        ("record R{x:Int} print(R(x:false));", "E0203"),
        ("record R{x:Int,x:Int}", "E0222"),
        ("record Int{}", "E0201"),
        ("record R{} fn R(){}", "E0201"),
        ("fn f(){} f(x:1);", "E0224"),
        ("print(1.x);", "E0225"),
        ("record R{x:Int} var r=R(x:1);r.no=2;", "E0221"),
    ] {
        assert_eq!(error(source), code, "{source}");
    }
}

#[test]
fn constructor_values_evaluate_once_in_source_order_and_paths_check_bounds_before_rhs() {
    assert_eq!(
        run(
            "record R{a:Int,b:Int} fn mark(n:Int)->Int{print(n);return n;} let r=R(b:mark(2),a:mark(1)); print(r);"
        ),
        ["2", "1", "{a: 1, b: 2}"]
    );
    let p = compile("record R{xs:List<Int>} var r=R(xs:[]); r.xs[0]=1/0;").unwrap();
    assert_eq!(p.run().unwrap_err().code, "E0310");
}

#[test]
fn record_printing_and_equality_reject_unit_fields_through_recursive_definitions() {
    assert_eq!(error("record R{v:Unit} print(R(v:print(1)));"), "E0209");
    assert_eq!(
        error("record A{next:List<B>} record B{next:List<A>,v:Unit} print(A(next:[]));"),
        "E0209"
    );
    assert!(compile("record A{next:List<B>} record B{next:List<A>} print(A(next:[]));").is_ok());
}

#[test]
fn record_value_depth_limits_stop_iterative_recursive_growth() {
    let p=compile("record Node{children:List<Node>} var n=Node(children:[]);var i=0;while i<100{n=Node(children:[n]);i=i+1;}").unwrap();
    assert_eq!(p.run().unwrap_err().code, "E0317");
}

#[test]
fn real_three_file_record_program_parses_inventory_updates_and_totals() {
    let p = project::load("examples/records/main.origin").unwrap();
    let output = p.run().unwrap();
    assert_eq!(&output[2..], ["730", "655"]);
    assert!(output[0].contains("quantity: 10"));
    assert!(output[1].contains("quantity: 7"));
    assert_eq!(p.modules().len(), 3);
}

#[test]
fn self_imported_types_and_constructor_aliases_preserve_local_declarations() {
    let p=project::compile_project("main.origin",&BTreeMap::from([("main.origin".into(),"import \"main.origin\" as this; record R{x:Int} fn make()->this.R{return this.R(x:1);} print(make().x);".into())])).unwrap();
    assert_eq!(p.run().unwrap(), ["1"]);
    assert!(
        p.modules()["main.origin"]
            .semantic()
            .symbols
            .iter()
            .any(|s| s.name == "R" && s.kind == SymbolKind::Record)
    );
}

#[test]
fn record_and_field_rename_preserve_resolved_types_and_other_record_fields() {
    let source = "record R{x:Int} record Other{x:Int} fn f(r:R)->Int{return r.x;} var r:R=R(x:1);r.x=2;print(f(r));print(Other(x:3));";
    let p = compile(source).unwrap();
    for (name, new_name) in [("R", "Renamed"), ("x", "value")] {
        let symbol = p
            .semantic()
            .symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap();
        let preview = edit::rename(
            &p,
            &edit::RenameRequest {
                schema_version: protocol::RENAME_SCHEMA.into(),
                expected_source: source.into(),
                symbol_id: symbol.id.clone(),
                new_name: new_name.into(),
            },
        )
        .unwrap();
        assert!(preview.new_source.contains("Other{x:Int}"));
        assert_eq!(
            compile(&preview.new_source).unwrap().run().unwrap(),
            ["2", "{x: 3}"]
        );
    }
}

#[test]
fn record_syntax_formats_idempotently_and_recovery_never_becomes_checked_execution() {
    let source = "record R{xs:List<Int>,label:Text} var r=R(label:\"β\",xs:[],);r.xs=push(r.xs,1);print(r.xs[0]);";
    let formatted = format(source).unwrap().formatted_source;
    assert!(!format(&formatted).unwrap().changed);
    assert_eq!(run(source), run(&formatted));
    assert!(parse(&formatted).unwrap().program.records.len() == 1);
    let recovered = parse_recovering("record Bad{x:} record Good{x:Int} let g=Good(x:1);").unwrap();
    assert!(!recovered.syntax_valid());
    assert_eq!(recovered.program.records[0].name.text, "Good");
}

fn files(items: &[(&str, &str)]) -> BTreeMap<String, String> {
    items
        .iter()
        .map(|(p, s)| (p.to_string(), s.to_string()))
        .collect()
}

#[test]
fn aliases_share_nominal_identity_but_distinct_module_declarations_do_not() {
    let mut sources = files(&[
        (
            "main.origin",
            "import \"a.origin\" as a; import \"./a.origin\" as alias; import \"b.origin\" as b; let x:alias.R=a.R(x:7); print(x.x);",
        ),
        ("a.origin", "record R{x:Int}"),
        ("b.origin", "record R{x:Int}"),
    ]);
    assert_eq!(
        project::compile_project("main.origin", &sources)
            .unwrap()
            .run()
            .unwrap(),
        ["7"]
    );
    sources
        .get_mut("main.origin")
        .unwrap()
        .push_str("let y:b.R=x;");
    let e = project::compile_project("main.origin", &sources).unwrap_err();
    assert_eq!(
        (e.path.as_str(), e.diagnostic.code.as_str()),
        ("main.origin", "E0203")
    );
}

#[test]
fn cyclic_imported_type_graphs_are_finite_and_type_only_aliases_are_inspectable() {
    let p = project::compile_project(
        "main.origin",
        &files(&[
            (
                "main.origin",
                "import \"a.origin\" as a; let x:List<a.A>=[]; print(x);",
            ),
            (
                "a.origin",
                "import \"b.origin\" as b; record A{next:List<b.B>}",
            ),
            (
                "b.origin",
                "import \"a.origin\" as a; record B{next:List<a.A>}",
            ),
        ]),
    )
    .unwrap();
    assert_eq!(p.run().unwrap(), ["[]"]);
    let inspection = p.inspect();
    let main = inspection["modules"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["path"] == "main.origin")
        .unwrap();
    assert_eq!(main["module_references"][0]["alias"], "a");
    assert!(
        p.modules()["main.origin"]
            .semantic()
            .references
            .iter()
            .any(|r| r.role == "type" && r.symbol_id.starts_with("a.origin#"))
    );
}

#[test]
fn imported_field_type_errors_report_the_definition_file_and_exact_token() {
    let sources = files(&[
        ("main.origin", "import \"model.origin\" as m;"),
        ("model.origin", "// β🙂\r\nrecord R{items:List<Missing>}"),
    ]);
    let e = project::compile_project("main.origin", &sources).unwrap_err();
    assert_eq!(e.path, "model.origin");
    assert_eq!(e.diagnostic.code, "E0220");
    assert_eq!(
        &sources[&e.path][e.diagnostic.span.start..e.diagnostic.span.end],
        "Missing"
    );
}

#[test]
fn project_record_and_field_renames_update_only_their_resolved_declarations() {
    let p = project::compile_project("main.origin", &files(&[
        ("main.origin", "import \"model.origin\" as m; import \"worker.origin\" as w; var r:m.R=m.R(x:4);r.x=w.read(r);print(r.x);print(m.Other(x:9).x);"),
        ("model.origin", "record R{x:Int} record Other{x:Int}"),
        ("worker.origin", "import \"model.origin\" as m; fn read(r:m.R)->Int{return r.x+1;}"),
    ])).unwrap();
    for (name, new_name) in [("R", "RenamedLonger"), ("x", "quantity")] {
        let symbol = p.modules()["model.origin"]
            .semantic()
            .symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap();
        let request = project::ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: p.sources(),
            symbol_id: symbol.id.clone(),
            new_name: new_name.into(),
        };
        let preview = project::rename(&p, &request).unwrap();
        assert!(preview.new_sources["model.origin"].contains("Other{x:Int}"));
        assert_eq!(
            preview
                .edits
                .iter()
                .map(|e| e.path.as_str())
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3
        );
        assert_eq!(
            project::compile_project("main.origin", &preview.new_sources)
                .unwrap()
                .run()
                .unwrap(),
            ["5", "9"]
        );
        let mut stale = request;
        stale
            .expected_sources
            .get_mut("worker.origin")
            .unwrap()
            .push(' ');
        assert_eq!(
            project::rename(&p, &stale).unwrap_err().diagnostic.code,
            "E0401"
        );
    }
}

#[test]
fn field_rename_collisions_and_record_capture_are_rejected() {
    let source = "record R{x:Int,y:Int} let r=R(x:1,y:2); print(r.x);";
    let p = compile(source).unwrap();
    for (name, new_name) in [("x", "y"), ("R", "print"), ("R", "record")] {
        let symbol = p
            .semantic()
            .symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap();
        assert!(
            edit::rename(
                &p,
                &edit::RenameRequest {
                    schema_version: protocol::RENAME_SCHEMA.into(),
                    expected_source: source.into(),
                    symbol_id: symbol.id.clone(),
                    new_name: new_name.into()
                }
            )
            .is_err()
        );
    }
}

#[test]
fn record_metadata_has_finite_types_field_owners_and_exact_reference_ranges() {
    let source = "record R{x:Int} fn f(r:R)->R{return r;} var r:R=R(x:1);r.x=2;print(f(r).x);";
    let p = compile(source).unwrap();
    let m = p.semantic();
    let descriptor = &m.records[0];
    let record = m
        .symbols
        .iter()
        .find(|s| s.id == descriptor.symbol_id)
        .unwrap();
    assert_eq!(record.kind, SymbolKind::Record);
    let field = m
        .symbols
        .iter()
        .find(|s| s.id == descriptor.fields[0])
        .unwrap();
    assert_eq!(field.scope, record.id);
    assert!(
        m.scopes
            .iter()
            .any(|s| s.id == record.id && s.owner == record.id)
    );
    for role in ["type", "construct", "initialize", "read", "write"] {
        assert!(
            m.references.iter().any(|r| r.role == role),
            "missing {role}"
        );
    }
    for reference in &m.references {
        let symbol = m
            .symbols
            .iter()
            .find(|s| s.id == reference.symbol_id)
            .unwrap();
        assert_eq!(
            &source[reference.span.start..reference.span.end],
            symbol.name
        );
    }
}

#[test]
fn field_and_index_mutation_cannot_bypass_recursive_value_depth_limit() {
    for source in [
        "record N{next:List<N>} var n=N(next:[]);var i=0;while i<100{n.next=[n];i=i+1;}",
        "record N{next:List<N>} var ns=[N(next:[])];var i=0;while i<100{ns[0].next=ns;i=i+1;}",
    ] {
        assert_eq!(compile(source).unwrap().run().unwrap_err().code, "E0317");
    }
}

#[test]
fn record_field_limit_and_long_recursive_type_graph_are_checked_without_expansion() {
    let fields = (0..1025)
        .map(|n| format!("f{n}:Int"))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(error(&format!("record Big{{{fields}}}")), "E0226");
    let mut source = String::new();
    for n in 0..2000 {
        source.push_str(&format!("record R{n}{{next:List<R{}>}}", (n + 1) % 2000));
    }
    source.push_str("print(R0(next:[]));");
    assert_eq!(run(&source), ["{next: []}"]);
}

#[test]
fn aggregate_record_weight_is_checked_on_construction_and_ancestor_update() {
    let text = "a".repeat(900_000);
    let prefix = format!("record R{{a:Text,b:Text,c:Text,d:Text,e:Text}} let s=\"{text}\";");
    for body in [
        "let r=R(a:s,b:s,c:s,d:s,e:s);",
        "var r=R(a:s,b:s,c:s,d:s,e:\"\");r.e=s;",
    ] {
        assert_eq!(
            compile(&(prefix.clone() + body))
                .unwrap()
                .run()
                .unwrap_err()
                .code,
            "E0312"
        );
    }
}

#[test]
fn generated_inventory_cases_match_independent_host_totals_and_preserve_copies() {
    for case in 0..240i64 {
        let entries: Vec<_> = (0..(case % 9 + 1))
            .map(|i| ((case * 17 + i * 11) % 97 + 1, (case * 5 + i * 3) % 21))
            .collect();
        let index = (case as usize * 7) % entries.len();
        let sold = entries[index].1 / 2;
        let initial = entries
            .iter()
            .map(|(p, q)| format!("Item(price:{p},quantity:{q})"))
            .collect::<Vec<_>>()
            .join(",");
        let source = format!(
            "record Item{{price:Int,quantity:Int}} fn total(items:List<Item>)->Int{{var i=0;var n=0;while i<len(items){{n=n+items[i].price*items[i].quantity;i=i+1;}}return n;}} let original=[{initial}];var changed=original;changed[{index}].quantity=changed[{index}].quantity-{sold};print(total(original));print(total(changed));print(original[{index}].quantity);"
        );
        let before: i64 = entries.iter().map(|(p, q)| p * q).sum();
        let after = before - entries[index].0 * sold;
        assert_eq!(
            run(&source),
            [
                before.to_string(),
                after.to_string(),
                entries[index].1.to_string()
            ],
            "case {case}"
        );
    }
}

#[test]
fn record_source_mutations_preserve_lossless_recovery_and_valid_formatting() {
    let source = "// β🙂\r\nrecord R{xs:List<Int>,tag:Text} var r=R(xs:[1,2],tag:\"β\");r.xs[0]=3;print(r.xs);";
    let boundaries: Vec<_> = source
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(source.len()))
        .collect();
    for (n, &at) in boundaries.iter().enumerate() {
        let mut mutations = vec![
            format!("{}@{}", &source[..at], &source[at..]),
            format!("{}:{{}}{}", &source[..at], &source[at..]),
        ];
        if let Some(&next) = boundaries.get(n + 1) {
            mutations.push(format!("{}{}", &source[..at], &source[next..]));
        }
        for text in mutations {
            let recovered = parse_recovering(&text).unwrap();
            let rebuilt: String = recovered
                .tokens
                .iter()
                .map(|t| &text[t.span.start..t.span.end])
                .collect();
            assert_eq!(rebuilt, text);
            for d in &recovered.diagnostics {
                assert!(text.get(d.span.start..d.span.end).is_some());
            }
            if recovered.syntax_valid() {
                let formatted = format(&text).unwrap().formatted_source;
                assert!(!format(&formatted).unwrap().changed);
                if let Ok(p) = compile(&text) {
                    assert_eq!(p.run(), compile(&formatted).unwrap().run());
                }
            }
        }
    }
}

#[test]
fn rename_rejects_previous_pre_record_wire_revisions() {
    let source = "record R{x:Int} print(R(x:1).x);";
    let p = compile(source).unwrap();
    let symbol = p.semantic().symbols.iter().find(|s| s.name == "R").unwrap();
    let request = edit::RenameRequest {
        schema_version: "origin.rename/0.4".into(),
        expected_source: source.into(),
        symbol_id: symbol.id.clone(),
        new_name: "Changed".into(),
    };
    assert_eq!(edit::rename(&p, &request).unwrap_err().code, "E0400");
    let p = project::compile_project("main.origin", &files(&[("main.origin", source)])).unwrap();
    let symbol = p.modules()["main.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "R")
        .unwrap();
    let request = project::ProjectRenameRequest {
        schema_version: "origin.project-rename/0.2".into(),
        expected_sources: p.sources(),
        symbol_id: symbol.id.clone(),
        new_name: "Changed".into(),
    };
    assert_eq!(
        project::rename(&p, &request).unwrap_err().diagnostic.code,
        "E0400"
    );
}
