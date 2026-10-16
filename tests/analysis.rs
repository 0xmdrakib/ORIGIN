use origin_lang::{
    analysis::{self, Limits},
    compile, compile_with_limits, edit, lexer, parse_recovering, project, protocol,
    semantic::SymbolKind,
};
use std::collections::BTreeMap;

#[test]
fn identifier_limit_agrees_with_lexer_and_checked_rename() {
    let name = "a".repeat(256);
    compile(&format!("let {name} = 1; print({name});")).unwrap();
    let error = compile(&format!("let {name}a = 1;")).unwrap_err();
    assert_eq!(error.code, "E0007");
    assert_eq!(error.span.end - error.span.start, 257);
    assert!(!lexer::is_identifier(&format!("{name}a")));
    let c = compile("let x=1; print(x);").unwrap();
    let id = c
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "x")
        .unwrap()
        .id
        .clone();
    let request = edit::RenameRequest {
        schema_version: protocol::RENAME_SCHEMA.into(),
        expected_source: c.source().into(),
        symbol_id: id,
        new_name: format!("{name}a"),
    };
    assert_eq!(edit::rename(&c, &request).unwrap_err().code, "E0404");
}

#[test]
fn lexical_token_boundary_includes_eof_and_recovery_is_lossless() {
    let source = ";".repeat(analysis::TOKEN_LIMIT - 1);
    assert_eq!(lexer::lex(&source).unwrap().len(), analysis::TOKEN_LIMIT);
    let recovered = parse_recovering(&source).unwrap();
    assert!(!recovered.diagnostics.iter().any(|d| d.code == "E0008"));
    let source = format!("{source}; 🧪");
    assert_eq!(lexer::lex(&source).unwrap_err().code, "E0008");
    let recovered = parse_recovering(&source).unwrap();
    assert!(recovered.diagnostics_truncated);
    assert!(recovered.tokens.len() <= analysis::TOKEN_LIMIT);
    assert_eq!(
        recovered.tokens.last().unwrap().kind,
        Some(lexer::TokenKind::Eof)
    );
    let mut cursor = 0;
    for token in &recovered.tokens {
        assert_eq!(token.span.start, cursor);
        assert!(source.is_char_boundary(token.span.end));
        cursor = token.span.end;
    }
    assert_eq!(cursor, source.len());
}

#[test]
fn long_identifier_recovery_preserves_the_invalid_region() {
    let source = format!("let {} = 1; print(2);", "a".repeat(257));
    let r = parse_recovering(&source).unwrap();
    assert!(r.diagnostics.iter().any(|d| d.code == "E0007"));
    let invalid = r.tokens.iter().find(|t| t.kind.is_none()).unwrap();
    assert_eq!(invalid.span.end - invalid.span.start, 257);
    assert_eq!(
        r.tokens
            .iter()
            .map(|t| &source[t.span.start..t.span.end])
            .collect::<String>(),
        source
    );
}

fn snapshot(path: &str) -> Result<project::ProjectCompilation, project::ProjectDiagnostic> {
    project::compile_project(path, &BTreeMap::from([(path.into(), String::new())]))
}
#[test]
fn portable_path_byte_component_and_depth_boundaries() {
    let path = [
        "a".repeat(255),
        "b".repeat(255),
        "c".repeat(255),
        "d".repeat(247),
        "a.origin".into(),
    ]
    .join("/");
    assert_eq!(path.len(), 1024);
    snapshot(&path).unwrap();
    assert_eq!(
        snapshot(&format!("a{path}")).unwrap_err().diagnostic.code,
        "E0501"
    );
    snapshot(&format!("{}.origin", "x".repeat(248))).unwrap();
    assert_eq!(
        snapshot(&format!("{}.origin", "x".repeat(249)))
            .unwrap_err()
            .diagnostic
            .code,
        "E0501"
    );
    snapshot(&format!("{}a.origin", "a/".repeat(63))).unwrap();
    assert_eq!(
        snapshot(&format!("{}a.origin", "a/".repeat(64)))
            .unwrap_err()
            .diagnostic
            .code,
        "E0501"
    );
    for path in [
        "CON.origin",
        "aux.txt/a.origin",
        "COM9.origin",
        "lpt1.origin",
        "dir./a.origin",
        "a//b.origin",
        "a/../a.origin",
    ] {
        assert_eq!(
            snapshot(path).unwrap_err().diagnostic.code,
            "E0501",
            "{path}"
        );
    }
    snapshot("COM0.origin").unwrap();
    snapshot("console.origin").unwrap();
}

#[test]
fn legacy_path_amplification_is_rejected_before_metadata_generation() {
    let path = format!("{}.origin", "a".repeat(4096));
    let e = snapshot(&path).unwrap_err();
    assert_eq!(e.diagnostic.code, "E0501");
    assert!(e.path.len() <= analysis::MODULE_PATH_BYTES);
}

#[test]
fn project_token_budget_is_shared_across_reachable_modules() {
    let source = format!("{}fn value()->Int{{return 1;}}", "//x\n".repeat(70_000));
    assert!(lexer::lex(&source).unwrap().len() < analysis::TOKEN_LIMIT);
    let sources = BTreeMap::from([
        (
            "main.origin".into(),
            format!("import \"b.origin\" as b;\n{source}"),
        ),
        ("b.origin".into(), source),
    ]);
    let e = project::compile_project("main.origin", &sources).unwrap_err();
    assert_eq!(e.diagnostic.code, "E0008");
}

#[test]
fn analysis_limits_are_inclusive_deterministic_and_host_controlled() {
    let source = "fn identity<T>(value:T)->T{return value;} let x=identity(7); print(x);";
    let c = compile(source).unwrap();
    let report = c.analysis_budget();
    assert!(report.identity_units > 0 && report.type_bytes > 0);
    let limits = Limits {
        identity_units: report.identity_units,
        type_bytes: report.type_bytes,
    };
    let exact = compile_with_limits(source, limits).unwrap();
    assert_eq!(exact.run().unwrap(), ["7"]);
    assert_eq!(
        exact.inspect()["analysis_budget"],
        serde_json::to_value(exact.analysis_budget()).unwrap()
    );
    for limits in [
        Limits {
            identity_units: report.identity_units - 1,
            ..limits
        },
        Limits {
            type_bytes: report.type_bytes - 1,
            ..limits
        },
    ] {
        assert_eq!(
            compile_with_limits(source, limits).unwrap_err().code,
            "E0296"
        );
    }
    assert_eq!(compile(source).unwrap().analysis_budget(), report);
    assert_eq!(
        compile_with_limits(
            source,
            Limits {
                identity_units: 0,
                type_bytes: u64::MAX
            }
        )
        .unwrap_err()
        .code,
        "E0296"
    );
}

#[test]
fn retained_symbol_expression_and_capture_type_bytes_are_charged() {
    let source = "record Box<T>{value:T} enum Maybe<T>{Some{value:T},None} fn identity<T>(value:T)->T{return value;} let n=identity(7); let f=fn [n](v:Int)->Int{return n+v;}; let b=Box(value:f); print(b.value(2));";
    // A callable must be invoked through a named value binding.
    let source = source.replace("print(b.value(2));", "let apply=b.value; print(apply(2));");
    let c = compile(&source).unwrap();
    let m = c.semantic();
    let mut total = 0u64;
    let mut count =
        |ty: &origin_lang::syntax::Type| total += serde_json::to_vec(ty).unwrap().len() as u64;
    for s in &m.symbols {
        if s.kind != SymbolKind::Builtin {
            for t in
                s.ty.iter()
                    .chain(s.parameters.iter().flatten())
                    .chain(s.type_parameters.iter())
            {
                count(t);
            }
        }
    }
    for e in &m.expressions {
        count(&e.ty);
    }
    for application in m.instantiations() {
        for ty in &application.arguments {
            count(ty);
        }
    }
    for c in &m.closures {
        for capture in &c.captures {
            count(&capture.ty);
        }
    }
    assert_eq!(c.analysis_budget().type_bytes, total);
}

#[test]
fn checked_rename_retains_host_limits_instead_of_resetting_to_defaults() {
    let source = "let x=1; print(x);";
    let report = compile(source).unwrap().analysis_budget();
    let c = compile_with_limits(
        source,
        Limits {
            identity_units: report.identity_units,
            type_bytes: report.type_bytes,
        },
    )
    .unwrap();
    let id = c
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "x")
        .unwrap()
        .id
        .clone();
    let request = edit::RenameRequest {
        schema_version: protocol::RENAME_SCHEMA.into(),
        expected_source: source.into(),
        symbol_id: id,
        new_name: "a".repeat(100),
    };
    assert_eq!(edit::rename(&c, &request).unwrap_err().code, "E0405");
    edit::rename(&compile(source).unwrap(), &request).unwrap();
}

#[test]
fn project_host_limits_and_rename_share_one_budget() {
    let sources = BTreeMap::from([
        (
            "main.origin".into(),
            "import \"other.origin\" as other; print(other.value());".into(),
        ),
        ("other.origin".into(), "fn value()->Int{return 2;}".into()),
    ]);
    let p = project::compile_project("main.origin", &sources).unwrap();
    let r = p.analysis_budget();
    let limits = Limits {
        identity_units: r.identity_units,
        type_bytes: r.type_bytes,
    };
    let p = project::compile_project_with_limits("main.origin", &sources, limits).unwrap();
    assert_eq!(
        p.inspect()["analysis_budget"],
        serde_json::to_value(p.analysis_budget()).unwrap()
    );
    let id = p.modules()["other.origin"]
        .semantic()
        .symbols
        .iter()
        .find(|s| s.name == "value")
        .unwrap()
        .id
        .clone();
    let request = project::ProjectRenameRequest {
        schema_version: protocol::PROJECT_RENAME_SCHEMA.into(),
        expected_sources: p.sources(),
        symbol_id: id,
        new_name: "a".repeat(100),
    };
    assert_eq!(
        project::rename(&p, &request).unwrap_err().diagnostic.code,
        "E0405"
    );
    assert_eq!(
        project::compile_project_with_limits(
            "main.origin",
            &sources,
            Limits {
                type_bytes: r.type_bytes - 1,
                ..limits
            }
        )
        .unwrap_err()
        .diagnostic
        .code,
        "E0296"
    );
}

#[test]
fn compound_source_signatures_and_generated_types_stop_before_unbounded_expansion() {
    let mut ty = "Int".to_owned();
    for _ in 0..7 {
        ty = format!("Fn({ty},{ty})->{ty}");
    }
    compile(&format!("fn consume(value:{ty}){{}}")).unwrap();
    let over = format!("Fn({ty},{ty})->{ty}");
    assert_eq!(
        compile(&format!("fn consume(value:{over}){{}}"))
            .unwrap_err()
            .code,
        "E0296"
    );
    let mut source =
        "fn expand<T>(value:T)->Fn(T,T)->T{return fn [value](a:T,b:T)->T{return value;};}let x0=1;"
            .to_owned();
    for i in 1..=6 {
        source.push_str(&format!("let x{i}=expand(x{});", i - 1));
    }
    compile(&source).unwrap();
    source.push_str("let x7=expand(x6);let x8=expand(x7);");
    let e = compile(&source).unwrap_err();
    assert!(matches!(e.code.as_str(), "E0243" | "E0296"), "{e:?}");
}

#[test]
fn unused_pattern_binding_payload_types_are_still_charged() {
    let a = "enum Choice<T>{Value{payload:T},Empty} let x:Choice<Int>=Choice::Value(payload:3); match x {Choice::Value{payload:v}=>{},Choice::Empty=>{}}";
    let c = compile(a).unwrap();
    let binding = c
        .semantic()
        .symbols
        .iter()
        .find(|s| s.kind == SymbolKind::PatternBinding)
        .unwrap();
    assert_eq!(binding.name, "v");
    let bytes = serde_json::to_vec(binding.ty.as_ref().unwrap())
        .unwrap()
        .len() as u64;
    let r = c.analysis_budget();
    assert_eq!(
        compile_with_limits(
            a,
            Limits {
                type_bytes: r.type_bytes - bytes,
                identity_units: r.identity_units
            }
        )
        .unwrap_err()
        .code,
        "E0296"
    );
}

#[test]
fn uri_encoding_limits_apply_before_filesystem_work() {
    use origin_lang::editor::uri;
    let prefix = if cfg!(windows) {
        "file:///C:/"
    } else {
        "file:///"
    };
    let uri = format!("{prefix}{}", "a".repeat(analysis::URI_BYTES - prefix.len()));
    assert!(uri::to_path(&uri).is_ok());
    assert!(
        uri::to_path(&format!("{uri}a"))
            .unwrap_err()
            .contains("limit")
    );
    let prefix = if cfg!(windows) { "C:/" } else { "/" };
    let path = std::path::PathBuf::from(format!("{prefix}{}", " ".repeat(analysis::URI_BYTES / 2)));
    assert!(uri::from_path(&path).unwrap_err().contains("limit"));
    let root = std::env::current_dir().unwrap();
    let path = uri::from_path(&root.join(format!("{}.origin", "a".repeat(256)))).unwrap();
    assert!(
        uri::relative(&root, &path)
            .unwrap_err()
            .contains("portable")
    );
}
