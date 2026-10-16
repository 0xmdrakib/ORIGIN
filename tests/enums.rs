use origin_lang::{compile, edit, format::format, parse_recovering, project, protocol};
use std::collections::BTreeMap;

fn run(source: &str) -> Vec<String> {
    compile(source).unwrap().run().unwrap()
}
fn code(source: &str) -> String {
    compile(source).unwrap_err().code
}
fn sources(files: &[(&str, &str)]) -> BTreeMap<String, String> {
    files
        .iter()
        .map(|(p, s)| (p.to_string(), s.to_string()))
        .collect()
}

#[test]
fn named_variants_construct_compare_and_match_typed_payloads() {
    let source = "enum Result{Ok{value:Int},Err{message:Text},Pending} let r=Result::Ok(value:42);match r{Result::Ok{value:n}=>{print(n);}Result::Err{message:e}=>{print(e);}Result::Pending=>{print(0);}}print(r==Result::Ok(value:42));print(r!=Result::Pending());print(Result::Err(message:\"β\"));";
    assert_eq!(run(source), ["42", "true", "true", "Err{message: \"β\"}"]);
}

#[test]
fn exhaustive_match_contributes_to_return_analysis_and_rejects_omissions_duplicates() {
    let prefix = "enum E{A{x:Int},B} ";
    assert_eq!(
        run(&(prefix.to_owned()
            + "fn f(e:E)->Int{match e{E::A{x:n}=>{return n;}E::B=>{return 9;}}}print(f(E::A(x:4)));print(f(E::B()));")),
        ["4", "9"]
    );
    assert_eq!(
        code(&(prefix.to_owned() + "match E::B(){E::A{x:n}=>{print(n);}}")),
        "E0233"
    );
    assert_eq!(
        code(&(prefix.to_owned() + "match E::B(){E::A{x:_}=>{}E::B=>{}E::B=>{}}")),
        "E0234"
    );
    assert_eq!(
        code(&(prefix.to_owned() + "fn f(e:E)->Int{match e{E::A{x:_}=>{return 1;}E::B=>{}}}")),
        "E0202"
    );
    assert_eq!(code("match 1{}"), "E0235");
}

#[test]
fn variant_and_pattern_fields_require_exact_checked_sets() {
    for (source, error) in [
        ("enum E{}", "E0231"),
        ("enum E{A,A}", "E0232"),
        ("enum E{A{x:Int,x:Bool}}", "E0222"),
        ("enum E{A} E::Missing();", "E0230"),
        ("record R{} R::A();", "E0230"),
        ("enum E{A} E();", "E0230"),
        ("enum E{A{x:Int}} E::A();", "E0223"),
        ("enum E{A{x:Int}} E::A(x:false);", "E0203"),
        ("enum E{A{x:Int}} E::A(no:1);", "E0221"),
        ("enum E{A{x:Int}} E::A(x:1,x:2);", "E0222"),
        ("enum E{A{x:Int}} match E::A(x:1){E::A=>{}}", "E0223"),
        (
            "enum E{A{x:Int}} match E::A(x:1){E::A{x:n,x:m}=>{}}",
            "E0222",
        ),
        ("enum E{A{x:Int}} match E::A(x:1){E::A{no:n}=>{}}", "E0221"),
        ("enum E{A} enum F{A} match E::A(){F::A=>{}}", "E0203"),
    ] {
        assert_eq!(code(source), error, "{source}");
    }
}

#[test]
fn pattern_bindings_are_immutable_arm_local_and_allow_explicit_discard() {
    assert_eq!(
        run(
            "enum E{A{x:Int},B{x:Text}}match E::A(x:3){E::A{x:n}=>{print(n);}E::B{x:n}=>{print(n);}}match E::B(x:\"ignored\"){E::A{x:_}=>{}E::B{x:_}=>{print(9);}}"
        ),
        ["3", "9"]
    );
    assert_eq!(
        code("enum E{A{x:Int}} match E::A(x:1){E::A{x:n}=>{n=2;}}"),
        "E0210"
    );
    assert_eq!(
        code("enum E{A{x:Int}} match E::A(x:1){E::A{x:n}=>{}}print(n);"),
        "E0206"
    );
    assert_eq!(
        code("enum E{A{x:Int}} let n=0;match E::A(x:1){E::A{x:n}=>{}}"),
        "E0201"
    );
}

#[test]
fn variant_initializers_and_scrutinee_evaluate_once_in_source_order() {
    assert_eq!(
        run(
            "enum E{A{x:Int,y:Int},B}fn mark(n:Int)->Int{print(n);return n;}fn get()->E{print(3);return E::A(y:mark(2),x:mark(1));}match get(){E::A{x:n,y:m}=>{print(n+m);}E::B=>{print(999);}}"
        ),
        ["3", "2", "1", "3"]
    );
}

#[test]
fn qualified_enums_work_across_aliases_self_imports_and_recursive_type_graphs() {
    let p=project::compile_project("main.origin",&sources(&[
        ("main.origin","import \"model.origin\" as m;import \"./model.origin\" as other;let e:other.E=m.E::A(next:[]);match e{other.E::A{next:xs}=>{print(len(xs));}m.E::B=>{print(1);}}"),
        ("model.origin","import \"model.origin\" as self; enum E{A{next:List<self.E>},B}"),
    ])).unwrap();
    assert_eq!(p.run().unwrap(), ["0"]);
    assert_eq!(p.modules()["model.origin"].semantic().enums.len(), 1);
    assert!(
        p.modules()["main.origin"]
            .semantic()
            .references
            .iter()
            .any(|r| r.role == "pattern" && r.symbol_id.starts_with("model.origin#"))
    );
}

#[test]
fn recursive_enum_values_and_graph_printability_obey_existing_limits() {
    assert_eq!(code("enum E{A,Hidden{x:Unit}} print(E::A());"), "E0209");
    assert_eq!(
        run("enum E{A,next{items:List<E>}} print(E::next(items:[]));"),
        ["next{items: []}"]
    );
    let p = compile(
        "enum E{Leaf,Node{next:E}} var e=E::Leaf();var i=0;while i<100{e=E::Node(next:e);i=i+1;}",
    )
    .unwrap();
    assert_eq!(p.run().unwrap_err().code, "E0317");
}

#[test]
fn enums_and_match_format_and_recover_without_checked_partial_execution() {
    let source = "enum E{A{x:List<Int>,},B,} match E::A(x:[],){E::A{x:n,}=>{print(len(n));},E::B=>{print(0);},}";
    let formatted = format(source).unwrap().formatted_source;
    assert!(!format(&formatted).unwrap().changed);
    assert_eq!(run(source), run(&formatted));
    let recovered = parse_recovering("enum Bad{A{x:}} enum Good{A} print(Good::A());").unwrap();
    assert!(!recovered.syntax_valid());
    assert_eq!(recovered.program.enums[0].name.text, "Good");
}

#[test]
fn enum_variant_field_and_pattern_binding_renames_preserve_resolved_structure() {
    let source = "enum E{A{x:Int},B}fn f(e:E)->Int{match e{E::A{x:n}=>{return n;}E::B=>{return 0;}}}print(f(E::A(x:7)));";
    let p = compile(source).unwrap();
    for (name, new_name) in [
        ("E", "OutcomeLong"),
        ("A", "Accepted"),
        ("x", "value"),
        ("n", "number"),
    ] {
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
        assert_eq!(run(&preview.new_source), ["7"]);
    }
}

#[test]
fn project_enum_renames_follow_constructors_patterns_and_type_annotations() {
    let p=project::compile_project("main.origin",&sources(&[
        ("main.origin","import \"model.origin\" as m;import \"worker.origin\" as w;let e:m.E=m.E::A(x:4);print(w.read(e));"),
        ("model.origin","enum E{A{x:Int},B} enum Other{A{x:Int}}"),
        ("worker.origin","import \"model.origin\" as m;fn read(e:m.E)->Int{match e{m.E::A{x:n}=>{return n;}m.E::B=>{return 0;}}}"),
    ])).unwrap();
    for (name, new_name) in [("E", "OutcomeLong"), ("A", "Accepted"), ("x", "value")] {
        let symbol = p.modules()["model.origin"]
            .semantic()
            .symbols
            .iter()
            .find(|s| s.name == name)
            .unwrap();
        let preview = project::rename(
            &p,
            &project::ProjectRenameRequest {
                schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
                expected_sources: p.sources(),
                symbol_id: symbol.id.clone(),
                new_name: new_name.into(),
            },
        )
        .unwrap();
        assert!(preview.new_sources["model.origin"].contains("enum Other{A{x:Int}}"));
        assert_eq!(
            project::compile_project("main.origin", &preview.new_sources)
                .unwrap()
                .run()
                .unwrap(),
            ["4"]
        );
        assert_eq!(
            preview
                .edits
                .iter()
                .map(|e| &e.path)
                .collect::<std::collections::BTreeSet<_>>()
                .len(),
            3
        );
    }
}

#[test]
fn real_recoverable_parser_keeps_processing_after_invalid_and_overflowing_rows() {
    let p = project::load("examples/errors/main.origin").unwrap();
    assert_eq!(
        p.run().unwrap(),
        [
            "[12, -3, 7, -9223372036854775808]",
            "[\"invalid decimal character at position 0\", \"integer out of range\", \"invalid decimal character at position 1\"]",
            "all rows processed"
        ]
    );
}

#[test]
fn generated_recoverable_integer_parsing_matches_independent_host_results() {
    let library = std::fs::read_to_string("examples/errors/numbers.origin").unwrap();
    let mut inputs = vec![
        "".to_string(),
        " ".into(),
        "+".into(),
        "-".into(),
        "β".into(),
        "0x10".into(),
        "1_0".into(),
        "9223372036854775807".into(),
        "9223372036854775808".into(),
        "-9223372036854775808".into(),
        "-9223372036854775809".into(),
    ];
    for n in -120i64..120 {
        inputs.push(format!(" {} ", n * 7919));
        inputs.push(format!("+{}", n.unsigned_abs()));
        inputs.push(format!("{n}x"));
    }
    for input in inputs {
        let main = format!(
            "import \"numbers.origin\" as n;match n.parse_number({}){{n.NumberResult::Ok{{value:v}}=>{{print(to_text(v));}}n.NumberResult::Err{{error:_}}=>{{print(\"error\");}}}}",
            serde_json::to_string(&input).unwrap()
        );
        let p = project::compile_project(
            "main.origin",
            &BTreeMap::from([
                ("main.origin".into(), main),
                ("numbers.origin".into(), library.clone()),
            ]),
        )
        .unwrap();
        let expected = input
            .trim()
            .parse::<i64>()
            .map(|v| v.to_string())
            .unwrap_or("error".into());
        assert_eq!(p.run().unwrap(), [expected], "input {input:?}");
    }
}

#[test]
fn match_flow_propagates_loop_exits_and_recreates_pattern_bindings() {
    assert_eq!(
        run(
            "enum Step{Skip,Add{n:Int},Stop}let steps=[Step::Skip(),Step::Add(n:3),Step::Add(n:4),Step::Stop()];var i=0;var sum=0;while i<len(steps){let step=steps[i];i=i+1;match step{Step::Skip=>{continue;}Step::Add{n:value}=>{sum=sum+value;}Step::Stop=>{break;}}}print(sum);print(i);"
        ),
        ["7", "4"]
    );
    assert_eq!(
        code("enum E{A,B}fn f(e:E)->Int{match e{E::A=>{return 1;}E::B=>{return 2;}}print(9);}"),
        "E0204"
    );
    assert_eq!(code("enum E{A}match E::A(){E::A=>{break;}}"), "E0211");
    assert_eq!(code("enum E{A}match E::A(){E::A=>{continue;}}"), "E0212");
}

#[test]
fn enums_records_and_lists_keep_copy_isolation_through_matching_and_updates() {
    assert_eq!(
        run(
            "record R{xs:List<Int>}enum E{Data{row:R},Empty}let original=[E::Data(row:R(xs:[1,2]))];var changed=original;match changed[0]{E::Data{row:r}=>{var copy=r;copy.xs[1]=9;changed[0]=E::Data(row:copy);}E::Empty=>{}}print(original);print(changed);"
        ),
        ["[Data{row: {xs: [1, 2]}}]", "[Data{row: {xs: [1, 9]}}]"]
    );
    assert_eq!(code("enum E{A{x:Int}}var e=E::A(x:1);e.x=2;"), "E0225");
}

#[test]
fn enum_metadata_owns_variant_fields_and_tracks_pattern_bindings_and_references() {
    let source = "enum E{A{x:Int},B}match E::A(x:4){E::A{x:n}=>{print(n);}E::B=>{}}";
    let p = compile(source).unwrap();
    let m = p.semantic();
    let descriptor = &m.enums[0];
    for variant in &descriptor.variants {
        let symbol = m
            .symbols
            .iter()
            .find(|s| s.id == variant.symbol_id)
            .unwrap();
        assert_eq!(symbol.scope, descriptor.symbol_id);
        for field in &variant.fields {
            assert_eq!(
                m.symbols.iter().find(|s| s.id == *field).unwrap().scope,
                symbol.id
            );
        }
    }
    assert!(m.symbols.iter().any(
        |s| s.kind == origin_lang::semantic::SymbolKind::PatternBinding
            && s.name == "n"
            && !s.mutable
    ));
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
        assert!(m.scopes.iter().any(|s| s.id == reference.scope));
    }
    assert!(m.references.iter().any(|r| r.role == "pattern"));
    let syntax = origin_lang::parse(source).unwrap();
    let origin_lang::syntax::StmtKind::Match { arms, .. } = &syntax.program.statements[0].kind
    else {
        panic!("expected match statement");
    };
    for arm in arms {
        let scope = format!("m{}", arm.span.start);
        let pattern = &arm.pattern;
        for name in std::iter::once(&pattern.enum_name)
            .chain(std::iter::once(&pattern.variant))
            .chain(pattern.fields.iter().map(|field| &field.name))
        {
            let reference = m
                .references
                .iter()
                .find(|reference| reference.span == name.span)
                .unwrap();
            assert_eq!(reference.scope, scope);
        }
    }
}

#[test]
fn variant_rename_collisions_and_pattern_discard_conversion_are_rejected() {
    let source =
        "enum E{A{x:Int,y:Int},B}match E::A(x:1,y:2){E::A{x:n,y:m}=>{print(n+m);}E::B=>{}}";
    let p = compile(source).unwrap();
    for (old, new) in [
        ("A", "B"),
        ("x", "y"),
        ("n", "m"),
        ("n", "_"),
        ("E", "match"),
        ("E", "enum"),
    ] {
        let symbol = p.semantic().symbols.iter().find(|s| s.name == old).unwrap();
        assert!(
            edit::rename(
                &p,
                &edit::RenameRequest {
                    schema_version: protocol::RENAME_SCHEMA.into(),
                    expected_source: source.into(),
                    symbol_id: symbol.id.clone(),
                    new_name: new.into()
                }
            )
            .is_err(),
            "{old}->{new}"
        );
    }
}

#[test]
fn enum_limits_cover_variant_counts_weights_and_depth_through_list_mutation() {
    let variants = (0..1025)
        .map(|n| format!("V{n}"))
        .collect::<Vec<_>>()
        .join(",");
    assert_eq!(code(&format!("enum E{{{variants}}}")), "E0231");
    let source = format!(
        "enum E{{A{{a:Text,b:Text,c:Text,d:Text,e:Text}}}}let s=\"{}\";E::A(a:s,b:s,c:s,d:s,e:s);",
        "a".repeat(900_000)
    );
    assert_eq!(compile(&source).unwrap().run().unwrap_err().code, "E0312");
    let p=compile("enum E{Leaf,Node{next:List<E>}}var xs=[E::Leaf()];var i=0;while i<100{xs[0]=E::Node(next:xs);i=i+1;}").unwrap();
    assert_eq!(p.run().unwrap_err().code, "E0317");
    let mut source = String::new();
    for n in 0..2000 {
        source.push_str(&format!(
            "enum E{n}{{Node{{next:List<E{}>}}}}",
            (n + 1) % 2000
        ));
    }
    source.push_str("print(E0::Node(next:[]));");
    assert_eq!(run(&source), ["Node{next: []}"]);
}

#[test]
fn enum_source_mutations_keep_lossless_recovery_and_formatter_ast_equivalence() {
    fn erase_spans(value: &mut serde_json::Value) {
        match value {
            serde_json::Value::Object(o) => {
                o.remove("span");
                for value in o.values_mut() {
                    erase_spans(value);
                }
            }
            serde_json::Value::Array(a) => {
                for value in a {
                    erase_spans(value);
                }
            }
            _ => {}
        }
    }
    let source =
        "// β🙂\r\nenum E{A{xs:List<Int>},B}match E::A(xs:[1]){E::A{xs:n}=>{print(n);}E::B=>{}}";
    let boundaries: Vec<_> = source
        .char_indices()
        .map(|(i, _)| i)
        .chain(std::iter::once(source.len()))
        .collect();
    for (n, &at) in boundaries.iter().enumerate() {
        let mut cases = vec![
            format!("{}@{}", &source[..at], &source[at..]),
            format!("{}::{}", &source[..at], &source[at..]),
        ];
        if let Some(&next) = boundaries.get(n + 1) {
            cases.push(format!("{}{}", &source[..at], &source[next..]));
        }
        for text in cases {
            let recovered = parse_recovering(&text).unwrap();
            assert_eq!(
                recovered
                    .tokens
                    .iter()
                    .map(|t| &text[t.span.start..t.span.end])
                    .collect::<String>(),
                text
            );
            if recovered.syntax_valid() {
                let formatted = format(&text).unwrap().formatted_source;
                assert!(!format(&formatted).unwrap().changed);
                let mut before =
                    serde_json::to_value(origin_lang::parse(&text).unwrap().program).unwrap();
                let mut after =
                    serde_json::to_value(origin_lang::parse(&formatted).unwrap().program).unwrap();
                erase_spans(&mut before);
                erase_spans(&mut after);
                assert_eq!(before, after);
                if let Ok(p) = compile(&text) {
                    assert_eq!(p.run(), compile(&formatted).unwrap().run());
                }
            }
        }
    }
}

#[test]
fn enum_rename_rejects_pre_enum_protocols_and_stale_dependencies() {
    let source = "enum E{A}print(E::A());";
    let p = compile(source).unwrap();
    let symbol = p.semantic().symbols.iter().find(|s| s.name == "E").unwrap();
    assert_eq!(
        edit::rename(
            &p,
            &edit::RenameRequest {
                schema_version: "origin.rename/0.6".into(),
                expected_source: source.into(),
                symbol_id: symbol.id.clone(),
                new_name: "F".into()
            }
        )
        .unwrap_err()
        .code,
        "E0400"
    );
    let p = project::compile_project("main.origin", &sources(&[("main.origin", source)])).unwrap();
    let symbol = p.modules()["main.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "E")
        .unwrap();
    let mut request = project::ProjectRenameRequest {
        schema_version: "origin.project-rename/0.3".into(),
        expected_sources: p.sources(),
        symbol_id: symbol.id.clone(),
        new_name: "F".into(),
    };
    assert_eq!(
        project::rename(&p, &request).unwrap_err().diagnostic.code,
        "E0400"
    );
    request.schema_version = protocol::PROJECT_RENAME_SCHEMA.into();
    request
        .expected_sources
        .get_mut("main.origin")
        .unwrap()
        .push(' ');
    assert_eq!(
        project::rename(&p, &request).unwrap_err().diagnostic.code,
        "E0401"
    );
}
