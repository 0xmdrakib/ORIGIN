use origin_lang::{
    compile,
    effects::{Context, Effect, EffectReport, GrantKind, Node, NodeKind, STANDALONE_PATH},
    project::{self, ProjectRenameRequest},
    protocol, stdlib,
};
use std::{collections::BTreeSet, process::Command};

fn node<'a>(report: &'a EffectReport, path: &str, name: &str) -> &'a Node {
    report
        .nodes
        .iter()
        .find(|n| n.path == path && n.name == name)
        .unwrap()
}
fn project(sources: &[(&str, &str)]) -> project::ProjectCompilation {
    project::compile_project(
        "main.origin",
        &sources
            .iter()
            .map(|(p, s)| ((*p).into(), (*s).into()))
            .collect(),
    )
    .unwrap()
}
fn validate(report: &EffectReport) {
    let ids: BTreeSet<_> = report.nodes.iter().map(|n| &n.id).collect();
    assert_eq!(ids.len(), report.nodes.len());
    let root = report
        .nodes
        .iter()
        .find(|n| n.id == report.entry_node)
        .unwrap();
    assert_eq!(root.kind, NodeKind::Script);
    assert!(root.entry_reachable);
    for n in &report.nodes {
        let source = &report.sources[&n.path];
        if let Some(span) = n.declaration {
            assert_eq!(&source[span.start..span.end], n.name);
        }
        for call in &n.calls {
            let target = report
                .nodes
                .iter()
                .find(|other| other.id == call.target)
                .unwrap();
            assert_eq!(&source[call.span.start..call.span.end], target.name);
            assert!(
                target
                    .transitive
                    .iter()
                    .all(|effect| n.transitive.contains(effect))
            );
        }
        for site in &n.sites {
            assert_eq!(
                &source[site.span.start..site.span.end],
                site.target.strip_prefix("builtin:").unwrap()
            );
            assert!(n.direct.contains(&site.effect));
        }
        assert!(n.direct.iter().all(|effect| n.transitive.contains(effect)));
        assert!(
            n.direct
                .windows(2)
                .all(|pair| (pair[0] as u8) < pair[1] as u8)
        );
        assert!(
            n.transitive
                .windows(2)
                .all(|pair| (pair[0] as u8) < pair[1] as u8)
        );
    }
}

#[test]
fn standalone_queries_resolved_calls_and_exact_direct_sites_without_execution() {
    let source = "// বাংলা😀\r\nfn square(x:Int)->Int{return x*x;} fn echo(x:Int)->Int{print(x);return x;} let value=echo(square(3)); print(value);";
    let c = compile(source).unwrap();
    let report = c.effects();
    assert_eq!(report.schema_version, protocol::EFFECTS_SCHEMA);
    assert_eq!(report.context, Context::Standalone);
    assert_eq!(report.sources[STANDALONE_PATH], source);
    assert_eq!(report, c.effects());
    let script = node(&report, STANDALONE_PATH, "<script>");
    assert_eq!(script.direct, [Effect::BufferedOutput]);
    assert_eq!(script.transitive, [Effect::BufferedOutput]);
    assert_eq!(script.calls.len(), 2);
    assert_eq!(
        node(&report, STANDALONE_PATH, "echo").direct,
        [Effect::BufferedOutput]
    );
    assert!(
        node(&report, STANDALONE_PATH, "square")
            .transitive
            .is_empty()
    );
    assert!(report.potential_grants.is_empty());
    validate(&report);
    assert_eq!(c.run().unwrap(), ["9", "9"]);
}

#[test]
fn unused_imports_and_functions_do_not_give_the_entry_file_authority_requirements() {
    let p = project(&[
        (
            "main.origin",
            "import \"worker.origin\" as w; print(w.square(6));",
        ),
        (
            "worker.origin",
            "import \"std:io\" as io; fn square(x:Int)->Int{return x*x;} fn load()->io.ReadResult{return io.read_text(\"input\");} fn save()->io.WriteResult{return io.write_text_new(\"output\",\"x\");}",
        ),
    ]);
    let report = p.effects();
    assert_eq!(report.sources, p.sources());
    assert_eq!(report.context, Context::Project);
    assert_eq!(report.entry_module, "main.origin");
    assert_eq!(report.entry_node, "main.origin#script");
    assert!(report.potential_grants.is_empty());
    for (name, effect) in [("load", Effect::FileRead), ("save", Effect::FileCreate)] {
        let helper = node(&report, "worker.origin", name);
        assert!(!helper.entry_reachable);
        assert!(helper.direct.is_empty());
        assert_eq!(helper.transitive, [effect]);
    }
    assert_eq!(p.run().unwrap(), ["36"]);
    validate(&report);
}

#[test]
fn cyclic_cross_module_calls_and_same_spelled_functions_propagate_only_resolved_edges() {
    let p = project(&[
        (
            "main.origin",
            "import \"a.origin\" as a; import \"b.origin\" as b; a.go();",
        ),
        ("a.origin", "import \"b.origin\" as b; fn go(){b.go();}"),
        (
            "b.origin",
            "import \"a.origin\" as a; import \"std:io\" as io; fn go(){io.read_text(\"input\");a.go();} fn unused(){io.write_text_new(\"output\",\"x\");}",
        ),
    ]);
    let report = p.effects();
    assert_eq!(report.potential_grants, [GrantKind::Read]);
    for path in ["a.origin", "b.origin"] {
        assert_eq!(node(&report, path, "go").transitive, [Effect::FileRead]);
        assert!(node(&report, path, "go").entry_reachable);
    }
    assert!(!node(&report, "b.origin", "unused").entry_reachable);
    assert!(
        !node(&report, "main.origin", "<script>")
            .transitive
            .contains(&Effect::FileCreate)
    );
    validate(&report);
}

#[test]
fn constant_branches_short_circuits_and_match_arms_are_conservative() {
    let p = project(&[(
        "main.origin",
        r#"
        import "std:io" as io;
        enum Choice{A,B}
        fn touch()->Bool{io.read_text("input");return true;}
        let skipped=false && touch();
        if false {io.write_text_new("output","x");}
        match Choice::A(){Choice::A=>{} Choice::B=>{print("skipped");}}
    "#,
    )]);
    let report = p.effects();
    assert_eq!(
        report.potential_grants,
        [GrantKind::Read, GrantKind::Create]
    );
    assert_eq!(
        node(&report, "main.origin", "<script>").transitive,
        [Effect::BufferedOutput, Effect::FileRead, Effect::FileCreate]
    );
    let mut host = origin_lang::host_io::IoHost::default();
    assert!(p.run_with_io(&mut host).unwrap().is_empty());
    assert!(host.report().events.is_empty());
    validate(&report);
}

#[test]
fn constructor_arguments_and_nested_control_flow_retain_the_enclosing_function_owner() {
    let p = project(&[(
        "main.origin",
        r#"
        import "std:io" as io;
        record Box{value:io.ReadResult}
        enum Choice{Has{item:Box},Empty}
        fn build()->Choice {
            var i=0;
            while i<1 {
                if true {return Choice::Has(item:Box(value:io.read_text("input")));}
                i=i+1;
            }
            return Choice::Empty();
        }
        build();
    "#,
    )]);
    let report = p.effects();
    assert_eq!(
        node(&report, "main.origin", "build").transitive,
        [Effect::FileRead]
    );
    assert_eq!(report.potential_grants, [GrantKind::Read]);
    assert_eq!(
        report
            .nodes
            .iter()
            .filter(|n| n.path == "main.origin")
            .count(),
        2
    );
    validate(&report);
}

#[test]
fn empty_host_effect_set_is_not_a_totality_or_trap_freedom_claim() {
    let c = compile("fn fail()->Int{return 1/0;} fail();").unwrap();
    let report = c.effects();
    assert!(report.nodes.iter().all(|n| n.transitive.is_empty()));
    assert!(report.potential_grants.is_empty());
    assert_eq!(c.run().unwrap_err().code, "E0304");
    // Analysis terminates on the call cycle without running it.
    let report = compile("fn recur(){recur();} recur();").unwrap().effects();
    assert!(
        report
            .nodes
            .iter()
            .all(|n| n.transitive.is_empty() && n.entry_reachable)
    );
}

#[test]
fn non_host_intrinsics_and_local_mutation_do_not_add_host_effect_sites() {
    let c = compile(
        r#"
        var list=[1]; list[0]=2;
        len("x");push(list,3);slice("x",0,1);range(0,1);split("a",",");
        join(["a"],",");trim("a");parse_int("1");to_text(1);assert(true);
    "#,
    )
    .unwrap();
    let report = c.effects();
    assert!(report.nodes[0].sites.is_empty());
    assert!(report.nodes[0].direct.is_empty());
    assert!(report.nodes[0].transitive.is_empty());
    assert!(report.nodes[0].calls.is_empty());
    validate(&report);
}

#[test]
fn generated_graphs_match_independent_reachability_oracle() {
    let mut state = 13579u32;
    for case in 0..120 {
        let count = 3 + case % 16;
        let mut edges = vec![Vec::new(); count];
        let mut seeds = vec![0u8; count];
        let mut source = String::from("import \"std:io\" as io;");
        for i in 0..count {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            seeds[i] = (state >> 12) as u8 & 7;
            source.push_str(&format!("fn f{i}(){{"));
            for _ in 0..3 {
                state = state.wrapping_mul(1664525).wrapping_add(1013904223);
                let target = (state as usize) % count;
                edges[i].push(target);
                source.push_str(&format!("f{target}();"));
            }
            for (bit, text) in [
                (1, "print(1);"),
                (2, "io.read_text(\"x\");"),
                (4, "io.write_text_new(\"x\",\"x\");"),
            ] {
                if seeds[i] & bit != 0 {
                    source.push_str(text);
                }
            }
            source.push('}');
        }
        source.push_str("f0();");
        let p = project(&[("main.origin", &source)]);
        let report = p.effects();
        for start in 0..count {
            let mut todo = vec![start];
            let mut visited = BTreeSet::new();
            let mut expected = 0;
            while let Some(i) = todo.pop() {
                if visited.insert(i) {
                    expected |= seeds[i];
                    todo.extend(&edges[i]);
                }
            }
            let wanted: Vec<_> = Effect::ALL
                .into_iter()
                .filter(|e| expected & *e as u8 != 0)
                .collect();
            assert_eq!(
                node(&report, "main.origin", &format!("f{start}")).transitive,
                wanted,
                "case={case}, start={start}"
            );
            if start == 0 {
                assert_eq!(node(&report, "main.origin", "<script>").transitive, wanted);
            }
        }
        validate(&report);
    }
}

#[test]
fn long_chains_use_finite_nonrecursive_analysis_and_linear_graph_output() {
    let count = 2000;
    let mut source = String::new();
    for i in 0..count {
        source.push_str(&format!("fn f{i}(){{"));
        if i + 1 == count {
            source.push_str("print(1);");
        } else {
            source.push_str(&format!("f{}();", i + 1));
        }
        source.push('}');
    }
    source.push_str("f0();");
    let report = compile(&source).unwrap().effects();
    assert_eq!(report.nodes.len(), count + 1);
    assert_eq!(
        report.nodes.iter().map(|n| n.calls.len()).sum::<usize>(),
        count
    );
    assert!(
        report
            .nodes
            .iter()
            .all(|n| n.transitive == [Effect::BufferedOutput] && n.entry_reachable)
    );
}

#[test]
fn checked_renames_and_aliases_keep_effects_but_use_fresh_source_spans() {
    let p = project(&[
        (
            "main.origin",
            "import \"worker.origin\" as a; import \"worker.origin\" as b; a.load();b.load();",
        ),
        (
            "worker.origin",
            "import \"std:io\" as io; fn load(){io.read_text(\"input\");}",
        ),
    ]);
    let before = p.effects();
    let symbol = node(&before, "worker.origin", "load");
    let preview = project::rename(
        &p,
        &ProjectRenameRequest {
            schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
            expected_sources: p.sources(),
            symbol_id: symbol.id.clone(),
            new_name: "load_input".into(),
        },
    )
    .unwrap();
    let updated = project::compile_project("main.origin", &preview.new_sources).unwrap();
    let after = updated.effects();
    assert_eq!(before.potential_grants, after.potential_grants);
    assert_eq!(
        node(&after, "worker.origin", "load_input").transitive,
        symbol.transitive
    );
    assert_eq!(
        node(&after, "worker.origin", "load_input").calls[0]
            .span
            .start,
        symbol.calls[0].span.start + "load_input".len() - "load".len()
    );
    assert_eq!(node(&after, "main.origin", "<script>").calls.len(), 2);
    assert_eq!(after.sources[stdlib::IO_KEY], stdlib::IO_SOURCE);
    validate(&after);
}

#[test]
fn cli_effect_queries_are_machine_readable_without_running_programs_or_accepting_grants() {
    let call = |args: &[&str]| {
        Command::new(env!("CARGO_BIN_EXE_origin"))
            .args(args)
            .output()
            .unwrap()
    };
    let output = call(&["effects", "examples/algorithms.origin"]);
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(report["schema_version"], protocol::EFFECTS_SCHEMA);
    assert_eq!(report["context"], "standalone");
    let output = call(&[
        "project-effects",
        "examples/errors/file_main.origin",
        "--json",
    ]);
    assert!(output.status.success());
    let report: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(
        report["potential_grants"],
        serde_json::json!(["read", "create"])
    );
    assert!(report.get("io").is_none());
    let output = call(&["effects", "examples/invalid.origin", "--json"]);
    assert_eq!(output.status.code(), Some(1));
    let error: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(error["schema_version"], protocol::DIAGNOSTICS_SCHEMA);
    assert_eq!(error["diagnostics"][0]["code"], "E0203");
    for args in [
        vec!["effects"],
        vec![
            "project-effects",
            "examples/errors/file_main.origin",
            "--allow-read",
            ".",
        ],
    ] {
        assert_eq!(call(&args).status.code(), Some(2));
    }
}

#[test]
fn host_effect_wire_matches_actual_cli_golden_snapshot() {
    let source = "fn echo(value: Int) -> Int { print(value); return value; } print(echo(3));";
    let actual = serde_json::to_value(compile(source).unwrap().effects()).unwrap();
    let expected: serde_json::Value =
        serde_json::from_str(include_str!("fixtures/effects.json")).unwrap();
    assert_eq!(actual, expected);
}
