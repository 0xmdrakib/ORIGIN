use origin_lang::{
    diagnostic::Span,
    editor::{
        Session,
        navigation::{self, Target},
        positions::{Encoding, LineIndex, Position, Range},
        transport, uri,
    },
    project,
};
use serde_json::{Value, json};
use std::{
    collections::BTreeMap,
    fs,
    io::{Cursor, Write},
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Workspace {
    root: PathBuf,
}
impl Workspace {
    fn new(sources: &[(&str, &str)]) -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "origin-editor-{}-{} 🧪 বাংলা#",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&root).unwrap();
        for (path, text) in sources {
            let file = root.join(path);
            fs::create_dir_all(file.parent().unwrap()).unwrap();
            fs::write(file, text).unwrap();
        }
        Self {
            root: fs::canonicalize(root).unwrap(),
        }
    }
    fn uri(&self, path: &str) -> String {
        uri::from_path(&self.root.join(path)).unwrap()
    }
    fn initialize(&self, encoding: &str, changes: bool) -> Value {
        json!({"rootUri":uri::from_path(&self.root).unwrap(),"initializationOptions":{"entry":"main.origin"},"capabilities":{"general":{"positionEncodings":[encoding]},"workspace":{"workspaceEdit":{"documentChanges":changes}},"textDocument":{"publishDiagnostics":{"versionSupport":true}}}})
    }
    fn session(&self) -> Session {
        let mut s = Session::default();
        assert!(
            request(&mut s, "initialize", self.initialize("utf-16", true))
                .get("error")
                .is_none()
        );
        s
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.root).unwrap();
    }
}
fn request(session: &mut Session, method: &str, params: Value) -> Value {
    session
        .handle(json!({"jsonrpc":"2.0","id":1,"method":method,"params":params}))
        .remove(0)
}
fn notify(session: &mut Session, method: &str, params: Value) -> Vec<Value> {
    session.handle(json!({"jsonrpc":"2.0","method":method,"params":params}))
}
fn open(s: &mut Session, uri: &str, text: &str, version: i32) -> Vec<Value> {
    notify(
        s,
        "textDocument/didOpen",
        json!({"textDocument":{"uri":uri,"languageId":"origin","version":version,"text":text}}),
    )
}
fn point(text: &str, byte: usize) -> Value {
    json!(
        LineIndex::new(text)
            .position(byte, Encoding::Utf16)
            .unwrap()
    )
}
fn query(s: &mut Session, method: &str, uri: &str, text: &str, byte: usize) -> Value {
    request(
        s,
        method,
        json!({"textDocument":{"uri":uri},"position":point(text, byte),"context":{"includeDeclaration":true}}),
    )
}

#[test]
fn effect_query_uses_checked_overlays_and_rejects_broken_or_unsynchronized_buffers() {
    let main = "import \"worker.origin\" as w; print(w.square(6));";
    let worker = "import \"std:io\" as io; fn square(x:Int)->Int{return x*x;}";
    let w = Workspace::new(&[("main.origin", main), ("worker.origin", worker)]);
    let mut s = w.session();
    let original = request(&mut s, "origin/effects", json!({}));
    assert_eq!(original["result"]["potential_grants"], json!([]));
    let changed = format!(
        "// unsaved বাংলা😀\r\n{}",
        worker.replace("return x*x;", "io.read_text(\"input\");return x*x;")
    );
    open(&mut s, &w.uri("worker.origin"), &changed, 1);
    let report = request(&mut s, "origin/effects", json!({}));
    assert_eq!(report["result"]["potential_grants"], json!(["read"]));
    assert_eq!(report["result"]["sources"]["worker.origin"], changed);
    let change = |s: &mut Session, text: &str, version| {
        notify(
            s,
            "textDocument/didChange",
            json!({"textDocument":{"uri":w.uri("worker.origin"),"version":version},"contentChanges":[{"text":text}]}),
        )
    };
    change(&mut s, &changed.replace("return x*x;", "return false;"), 2);
    assert_eq!(
        request(&mut s, "origin/effects", json!({}))["error"]["code"],
        -32803
    );
    change(&mut s, &changed, 2); // Equal version loses synchronization.
    assert_eq!(
        request(&mut s, "origin/effects", json!({}))["error"]["code"],
        -32803
    );
    change(&mut s, &changed, 3);
    assert_eq!(
        request(&mut s, "origin/effects", json!({}))["result"],
        report["result"]
    );
    notify(
        &mut s,
        "textDocument/didClose",
        json!({"textDocument":{"uri":w.uri("worker.origin")}}),
    );
    assert_eq!(
        request(&mut s, "origin/effects", json!({}))["result"],
        original["result"]
    );
    assert_eq!(
        fs::read_to_string(w.root.join("worker.origin")).unwrap(),
        worker
    );
}

#[test]
fn effect_query_requires_initialization_and_explicit_empty_parameters() {
    let w = Workspace::new(&[("main.origin", "assert(false);")]);
    let mut s = Session::default();
    assert_eq!(
        request(&mut s, "origin/effects", json!({}))["error"]["code"],
        -32002
    );
    let initialized = request(&mut s, "initialize", w.initialize("utf-16", true));
    assert_eq!(
        initialized["result"]["capabilities"]["experimental"]["originEffects"],
        true
    );
    for params in [Value::Null, json!([]), json!({"node":"script"})] {
        assert_eq!(
            request(&mut s, "origin/effects", params)["error"]["code"],
            -32602
        );
    }
    // A checked query succeeds even though executing this program would trap.
    assert!(
        request(&mut s, "origin/effects", json!({}))
            .get("error")
            .is_none()
    );
}

#[test]
fn position_encodings_match_independent_unicode_and_line_oracle() {
    let mut texts: Vec<String> = [
        "",
        "a\r\nβ😀z\rবাংলা\n",
        "😀a",
        "\n\r\r\n",
        "/*日本語*/let x=1;",
        "x\rβ\nx",
    ]
    .into_iter()
    .map(str::to_owned)
    .collect();
    let alphabet = ["a", "β", "😀", "ব", "\r", "\n", "\r\n", "日", " "];
    let mut seed = 17u32;
    for _ in 0..200 {
        let mut generated = String::new();
        for _ in 0..30 {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            generated.push_str(alphabet[(seed as usize) % alphabet.len()]);
        }
        texts.push(generated);
    }
    for text in &texts {
        let index = LineIndex::new(text);
        for encoding in [Encoding::Utf8, Encoding::Utf16, Encoding::Utf32] {
            for offset in text
                .char_indices()
                .map(|(i, _)| i)
                .chain(std::iter::once(text.len()))
            {
                if offset > 0
                    && text.as_bytes().get(offset) == Some(&b'\n')
                    && text.as_bytes()[offset - 1] == b'\r'
                {
                    continue;
                }
                let mut line = 0;
                let mut column = 0;
                let mut chars = text[..offset].chars().peekable();
                while let Some(c) = chars.next() {
                    if c == '\r' || c == '\n' {
                        if c == '\r' && chars.peek() == Some(&'\n') {
                            chars.next();
                        }
                        line += 1;
                        column = 0;
                    } else {
                        column += match encoding {
                            Encoding::Utf8 => c.to_string().len(),
                            Encoding::Utf16 => c.to_string().encode_utf16().count(),
                            Encoding::Utf32 => 1,
                        };
                    }
                }
                let expected = Position {
                    line,
                    character: column as u32,
                };
                assert_eq!(
                    index.position(offset, encoding).unwrap(),
                    expected,
                    "{text:?} {offset}"
                );
                assert_eq!(index.offset(expected, encoding).unwrap(), offset);
            }
        }
    }
}

#[test]
fn positions_reject_split_scalars_and_reversed_ranges_and_clamp_long_columns() {
    let index = LineIndex::new("a😀β\r\nx");
    assert!(
        index
            .offset(
                Position {
                    line: 0,
                    character: 2
                },
                Encoding::Utf16
            )
            .is_err()
    );
    assert!(
        index
            .offset(
                Position {
                    line: 0,
                    character: 3
                },
                Encoding::Utf8
            )
            .is_err()
    );
    assert_eq!(
        index
            .offset(
                Position {
                    line: 0,
                    character: 999
                },
                Encoding::Utf16
            )
            .unwrap(),
        7
    );
    assert!(
        index
            .offset(
                Position {
                    line: 3,
                    character: 0
                },
                Encoding::Utf16
            )
            .is_err()
    );
    assert!(
        index
            .span(
                Range {
                    start: Position {
                        line: 1,
                        character: 1
                    },
                    end: Position {
                        line: 0,
                        character: 0
                    }
                },
                Encoding::Utf16
            )
            .is_err()
    );
    assert!(index.position(2, Encoding::Utf16).is_err());
}

#[test]
fn file_uris_roundtrip_escaped_unicode_and_reject_remote_traversal_and_bad_escapes() {
    let w = Workspace::new(&[("main.origin", "")]);
    let root_uri = uri::from_path(&w.root).unwrap();
    assert!(root_uri.contains("%23") && root_uri.contains("%20") && root_uri.contains("%F0"));
    assert_eq!(
        fs::canonicalize(uri::to_path(&root_uri).unwrap()).unwrap(),
        w.root
    );
    assert_eq!(
        uri::relative(&w.root, &w.uri("new.origin")).unwrap(),
        "new.origin"
    );
    for bad in [
        "https://example.com/x.origin",
        "file://remote/share/x.origin",
        "file:///C:/x/../a.origin",
        "file:///C:/x/./a.origin",
        "file:///C:/x%00.origin",
        "file:///C:/x%5Cfoo.origin",
        "file:///C:/x%ZZ.origin",
        "file:///C:/x?query",
    ] {
        assert!(uri::to_path(bad).is_err(), "{bad}");
    }
    assert!(
        uri::relative(
            &w.root,
            &uri::from_path(&std::env::temp_dir().join("outside.origin")).unwrap()
        )
        .is_err()
    );
}

#[test]
fn navigation_resolves_nominal_fields_variants_bindings_and_aliases_by_identity() {
    let main = "import \"lib.origin\" as a;record R{x:Int}let r=R(x:2);match a.E::A(x:r.x){a.E::A{x:n}=>{print(n);}}";
    let lib = "enum E{A{x:Int}}";
    let project = project::compile_project(
        "main.origin",
        &BTreeMap::from([
            ("main.origin".into(), main.into()),
            ("lib.origin".into(), lib.into()),
        ]),
    )
    .unwrap();
    for (needle, name, path) in [
        ("E::A", "E", "lib.origin"),
        ("A(x", "A", "lib.origin"),
        ("x:r.x", "x", "lib.origin"),
        ("x){a", "x", "main.origin"),
        ("n);", "n", "main.origin"),
    ] {
        let target =
            navigation::target_at(&project, "main.origin", main.find(needle).unwrap()).unwrap();
        let Target::Symbol {
            symbol,
            path: actual,
            ..
        } = &target
        else {
            panic!("expected symbol");
        };
        assert_eq!(symbol.name, name);
        assert_eq!(*actual, path);
        assert!(navigation::references(&project, &target, true).len() >= 2);
    }
    let alias = navigation::target_at(&project, "main.origin", main.find("a.E").unwrap()).unwrap();
    assert!(matches!(alias, Target::Alias { .. }));
    assert_eq!(navigation::references(&project, &alias, true).len(), 3);
    assert!(navigation::target_at(&project, "main.origin", main.find("match").unwrap()).is_none());
}

#[test]
fn lifecycle_negotiates_encodings_and_requires_initialization_and_shutdown() {
    let w = Workspace::new(&[("main.origin", "")]);
    let mut s = Session::default();
    assert_eq!(
        request(&mut s, "unknown", json!({}))["error"]["code"],
        -32002
    );
    assert!(notify(&mut s, "initialized", json!({})).is_empty());
    let r = request(&mut s, "initialize", w.initialize("utf-8", true));
    assert_eq!(r["result"]["capabilities"]["positionEncoding"], "utf-8");
    assert_eq!(r["result"]["capabilities"]["textDocumentSync"]["change"], 2);
    assert_eq!(
        request(&mut s, "initialize", w.initialize("utf-16", true))["error"]["code"],
        -32600
    );
    assert_eq!(
        request(&mut s, "unknown", json!({}))["error"]["code"],
        -32601
    );
    assert_eq!(
        request(&mut s, "shutdown", Value::Null)["result"],
        Value::Null
    );
    assert_eq!(
        request(&mut s, "unknown", json!({}))["error"]["code"],
        -32600
    );
    notify(&mut s, "exit", Value::Null);
    assert_eq!(s.exit_code(), Some(0));
    let mut s = Session::default();
    notify(&mut s, "exit", Value::Null);
    assert_eq!(s.exit_code(), Some(1));
    let mut s = Session::default();
    let mut init = w.initialize("utf-16", false);
    init["capabilities"] = json!({});
    assert_eq!(
        request(&mut s, "initialize", init)["result"]["capabilities"]["positionEncoding"],
        "utf-16"
    );
}

#[test]
fn cross_file_definition_references_hover_and_module_navigation_use_unsaved_text() {
    let main = "import \"lib.origin\" as a;print(a.answer());";
    let disk = "fn answer()->Int{return 1;}";
    let edited = "//😀\r\nfn answer()->Int{return 42;}";
    let w = Workspace::new(&[("main.origin", main), ("lib.origin", disk)]);
    let mut s = w.session();
    open(&mut s, &w.uri("lib.origin"), edited, 7);
    let r = query(
        &mut s,
        "textDocument/definition",
        &w.uri("main.origin"),
        main,
        main.find("answer").unwrap(),
    );
    assert_eq!(r["result"]["uri"], w.uri("lib.origin"));
    assert_eq!(
        r["result"]["range"]["start"],
        point(edited, edited.find("answer").unwrap())
    );
    let r = query(
        &mut s,
        "textDocument/references",
        &w.uri("lib.origin"),
        edited,
        edited.find("answer").unwrap(),
    );
    assert_eq!(r["result"].as_array().unwrap().len(), 2);
    let r = query(
        &mut s,
        "textDocument/hover",
        &w.uri("main.origin"),
        main,
        main.find("answer").unwrap(),
    );
    assert_eq!(r["result"]["contents"]["value"], "fn answer() -> Int");
    let builtin = query(
        &mut s,
        "textDocument/hover",
        &w.uri("main.origin"),
        main,
        main.find("print").unwrap(),
    );
    assert!(
        builtin["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .starts_with("builtin print\n")
    );
    assert!(
        query(
            &mut s,
            "textDocument/definition",
            &w.uri("main.origin"),
            main,
            main.find("print").unwrap()
        )["result"]
            .is_null()
    );
    let r = query(
        &mut s,
        "textDocument/definition",
        &w.uri("main.origin"),
        main,
        main.find("a.answer").unwrap(),
    );
    assert_eq!(r["result"]["uri"], w.uri("lib.origin"));
    assert_eq!(fs::read_to_string(w.root.join("lib.origin")).unwrap(), disk);
}

#[test]
fn ordered_incremental_changes_apply_atomically_and_bad_versions_require_resynchronization() {
    let old = "let banner=\"😀\";let x=1;print(x);";
    let w = Workspace::new(&[("main.origin", old)]);
    let u = w.uri("main.origin");
    let mut s = w.session();
    open(&mut s, &u, old, 1);
    let x = old.find("x=1").unwrap();
    let range = LineIndex::new(old).range(Span::new(x, x + 1), Encoding::Utf16);
    let new = old.replacen("x=1", "answer=1", 1);
    let usage = new.rfind('x').unwrap();
    let range2 = LineIndex::new(&new).range(Span::new(usage, usage + 1), Encoding::Utf16);
    let expected = new[..usage].to_owned() + "answer" + &new[usage + 1..];
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":2},"contentChanges":[{"range":range,"rangeLength":1,"text":"answer"},{"range":range2,"text":"answer"}]}),
    );
    assert_eq!(
        query(
            &mut s,
            "textDocument/hover",
            &u,
            &expected,
            expected.find("answer").unwrap()
        )["result"]["contents"]["value"],
        "answer: Int"
    );
    let messages = notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":2},"contentChanges":[{"text":"let wrong=true;"}]}),
    );
    assert!(messages.iter().any(|m| m["method"] == "window/logMessage"));
    assert_eq!(
        query(&mut s, "textDocument/hover", &u, &expected, 0)["error"]["code"],
        -32803
    );
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":3},"contentChanges":[{"text":expected}]}),
    );
    assert!(
        query(
            &mut s,
            "textDocument/hover",
            &u,
            &expected,
            expected.find("answer").unwrap()
        )
        .get("error")
        .is_none()
    );
    assert_eq!(fs::read_to_string(w.root.join("main.origin")).unwrap(), old);
}

#[test]
fn failed_multi_change_does_not_commit_a_valid_prefix_and_scalar_splits_are_rejected() {
    let text = "let banner=\"😀\";let x=1;";
    let w = Workspace::new(&[("main.origin", text)]);
    let u = w.uri("main.origin");
    let mut s = w.session();
    open(&mut s, &u, text, 1);
    let messages = notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":2},"contentChanges":[{"text":"let banner=\"😀\";let y=2;"},{"range":{"start":{"line":0,"character":13},"end":{"line":0,"character":14}},"text":"oops"}]}),
    );
    assert!(messages.iter().any(|m| m["method"] == "window/logMessage"));
    assert!(
        request(
            &mut s,
            "textDocument/documentSymbol",
            json!({"textDocument":{"uri":u}})
        )
        .get("error")
        .is_some()
    );
    // Full text at version 2 still works: the failed batch did not commit it.
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":2},"contentChanges":[{"text":text}]}),
    );
    assert_eq!(
        query(
            &mut s,
            "textDocument/hover",
            &u,
            text,
            text.find("x=").unwrap()
        )["result"]["contents"]["value"],
        "x: Int"
    );
}

#[test]
fn diagnostics_clear_after_repair_and_close_reverts_to_disk_dependency() {
    let main = "import \"lib.origin\" as a;print(a.f());";
    let lib = "fn f()->Int{return 1;}";
    let w = Workspace::new(&[("main.origin", main), ("lib.origin", lib)]);
    let u = w.uri("lib.origin");
    let mut s = w.session();
    let messages = open(&mut s, &u, "fn f()->Int{return false;}", 4);
    assert!(messages.iter().any(|m| {
        m["params"]["diagnostics"]
            .as_array()
            .is_some_and(|a| !a.is_empty())
            && m["params"]["version"] == 4
    }));
    assert!(
        query(
            &mut s,
            "textDocument/definition",
            &w.uri("main.origin"),
            main,
            main.find("f()").unwrap()
        )
        .get("error")
        .is_some()
    );
    let messages = notify(
        &mut s,
        "textDocument/didClose",
        json!({"textDocument":{"uri":u}}),
    );
    assert!(
        messages
            .iter()
            .any(|m| m["params"]["uri"] == u && m["params"]["diagnostics"] == json!([]))
    );
    assert!(
        query(
            &mut s,
            "textDocument/definition",
            &w.uri("main.origin"),
            main,
            main.find("f()").unwrap()
        )
        .get("error")
        .is_none()
    );
}

#[test]
fn rename_returns_compiler_validated_versioned_edits_and_rejects_capture() {
    let main = "import \"lib.origin\" as a;print(a.f());";
    let lib = "fn f()->Int{return 1;}";
    let w = Workspace::new(&[("main.origin", main), ("lib.origin", lib)]);
    let mut s = w.session();
    open(&mut s, &w.uri("main.origin"), main, 9);
    open(&mut s, &w.uri("lib.origin"), lib, 5);
    let params = json!({"textDocument":{"uri":w.uri("main.origin")},"position":point(main,main.find("f()").unwrap()),"newName":"answer"});
    let r = request(&mut s, "textDocument/prepareRename", params.clone());
    assert_eq!(r["result"]["placeholder"], "f");
    let r = request(&mut s, "textDocument/rename", params);
    let changes = r["result"]["documentChanges"].as_array().unwrap();
    assert_eq!(changes.len(), 2);
    assert!(changes.iter().any(|c| c["textDocument"]["version"] == 9));
    assert!(changes.iter().any(|c| c["textDocument"]["version"] == 5));
    assert!(changes.iter().all(|c| c["edits"][0]["newText"] == "answer"));
    let invalid = json!({"textDocument":{"uri":w.uri("main.origin")},"position":point(main,main.find("f()").unwrap()),"newName":"print"});
    assert_eq!(
        request(&mut s, "textDocument/rename", invalid)["error"]["code"],
        -32803
    );
    assert_eq!(
        fs::read_to_string(w.root.join("main.origin")).unwrap(),
        main
    );
}

#[test]
fn symbols_survive_syntax_errors_and_formatting_uses_current_buffer_without_execution() {
    let w = Workspace::new(&[("main.origin", "")]);
    let u = w.uri("main.origin");
    let mut s = w.session();
    let broken = "let bad=;fn after()->Int{return 2;}";
    open(&mut s, &u, broken, 1);
    let r = request(
        &mut s,
        "textDocument/documentSymbol",
        json!({"textDocument":{"uri":u}}),
    );
    assert_eq!(r["result"][0]["name"], "after");
    let text = "let x: Int=false;print(x);";
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":2},"contentChanges":[{"text":text}]}),
    );
    let r = request(
        &mut s,
        "textDocument/formatting",
        json!({"textDocument":{"uri":u},"options":{"tabSize":4,"insertSpaces":true}}),
    );
    assert_eq!(
        r["result"][0]["newText"],
        "let x: Int = false;\nprint(x);\n"
    );
    assert_eq!(fs::read_to_string(w.root.join("main.origin")).unwrap(), "");
}

#[test]
fn new_unsaved_entry_and_disk_refresh_do_not_use_stale_semantics() {
    let w = Workspace::new(&[]);
    let u = w.uri("main.origin");
    let mut s = w.session();
    let text = "let x=1;print(x);";
    open(&mut s, &u, text, 1);
    assert_eq!(
        query(
            &mut s,
            "textDocument/hover",
            &u,
            text,
            text.find("x=").unwrap()
        )["result"]["contents"]["value"],
        "x: Int"
    );
    notify(
        &mut s,
        "textDocument/didClose",
        json!({"textDocument":{"uri":u}}),
    );
    fs::write(w.root.join("main.origin"), "let x=true;print(x);").unwrap();
    assert_eq!(
        query(&mut s, "textDocument/hover", &u, "let x=true;print(x);", 4)["result"]["contents"]["value"],
        "x: Bool"
    );
}

#[test]
fn transport_rejects_ambiguous_headers_truncation_oversize_and_non_utf8_charset() {
    for bytes in [
        b"Content-Length: 1\r\nContent-Length: 1\r\n\r\nx".as_slice(),
        b"Content-Length: 8388609\r\n\r\n",
        b"Content-Length: 3\r\n\r\nx",
        b"Content-Length: 1\n\nx",
        b"Content-Type: application/vscode-jsonrpc; charset=latin1\r\nContent-Length: 1\r\n\r\nx",
        b"Other: value\r\n\r\nx",
    ] {
        assert!(transport::read_frame(&mut Cursor::new(bytes)).is_err());
    }
    assert!(transport::read_frame(&mut Cursor::new(vec![b'a'; 8193])).is_err());
    assert!(
        transport::read_frame(&mut Cursor::new(Vec::<u8>::new()))
            .unwrap()
            .is_none()
    );
}

fn frame(message: &Value) -> Vec<u8> {
    let body = serde_json::to_vec(message).unwrap();
    let mut bytes = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
    bytes.extend(body);
    bytes
}
// Independent output parser: do not validate the implementation with itself.
fn frames(mut bytes: &[u8]) -> Vec<Value> {
    let mut output = Vec::new();
    while !bytes.is_empty() {
        let end = bytes.windows(4).position(|b| b == b"\r\n\r\n").unwrap();
        let header = std::str::from_utf8(&bytes[..end]).unwrap();
        let length: usize = header
            .strip_prefix("Content-Length: ")
            .unwrap()
            .parse()
            .unwrap();
        bytes = &bytes[end + 4..];
        output.push(serde_json::from_slice(&bytes[..length]).unwrap());
        bytes = &bytes[length..];
    }
    output
}

#[test]
fn real_stdio_process_handles_fragmented_unicode_frames_parse_errors_and_clean_shutdown() {
    let w = Workspace::new(&[("main.origin", "let x=1;print(x);")]);
    let messages = [
        json!({"jsonrpc":"2.0","id":"init","method":"initialize","params":w.initialize("utf-16",true)}),
        json!({"jsonrpc":"2.0","method":"textDocument/didOpen","params":{"textDocument":{"uri":w.uri("main.origin"),"version":1,"text":"let banner=\"😀\";let x=1;print(x);"}}}),
        json!({"jsonrpc":"2.0","id":2,"method":"textDocument/definition","params":{"textDocument":{"uri":w.uri("main.origin")},"position":{"line":0,"character":30}}}),
        json!({"jsonrpc":"2.0","id":3,"method":"shutdown","params":null}),
        json!({"jsonrpc":"2.0","method":"exit"}),
    ];
    let mut child = Command::new(env!("CARGO_BIN_EXE_origin-lsp"))
        .arg("--stdio")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    input.write_all(b"Content-Length: 1\r\n\r\n{").unwrap();
    for message in messages {
        for chunk in frame(&message).chunks(3) {
            input.write_all(chunk).unwrap();
        }
    }
    drop(input);
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    let output = frames(&output.stdout);
    assert_eq!(output[0]["error"]["code"], -32700);
    assert_eq!(output[1]["id"], "init");
    assert!(
        output
            .iter()
            .any(|m| m["id"] == 2 && m["result"]["range"]["start"]["character"] == 20)
    );
    assert!(
        output
            .iter()
            .any(|m| m["id"] == 3 && m.get("result") == Some(&Value::Null))
    );
}

#[test]
fn negotiated_utf8_utf32_queries_changes_and_unversioned_rename_use_correct_units() {
    for (name, units) in [("utf-8", 4usize), ("utf-32", 1usize)] {
        let text = "let banner=\"😀β\";let x=1;print(x);";
        let w = Workspace::new(&[("main.origin", text)]);
        let u = w.uri("main.origin");
        let mut s = Session::default();
        request(&mut s, "initialize", w.initialize(name, false));
        open(&mut s, &u, text, 1);
        let column = |prefix: &str| {
            if name == "utf-8" {
                prefix.len()
            } else {
                prefix.chars().count()
            }
        };
        let at = text.rfind('x').unwrap();
        let params = json!({"textDocument":{"uri":u},"position":{"line":0,"character":column(&text[..at])},"newName":"answer"});
        let r = request(&mut s, "textDocument/definition", params.clone());
        assert_eq!(
            r["result"]["range"]["start"]["character"],
            column(&text[..text.find("x=").unwrap()])
        );
        let r = request(&mut s, "textDocument/rename", params);
        assert_eq!(r["result"]["changes"][&u].as_array().unwrap().len(), 2);
        let emoji = text.find('😀').unwrap();
        let start = column(&text[..emoji]);
        let messages = notify(
            &mut s,
            "textDocument/didChange",
            json!({"textDocument":{"uri":u,"version":2},"contentChanges":[{"range":{"start":{"line":0,"character":start},"end":{"line":0,"character":start+units}},"rangeLength":units,"text":"ZZ"}]}),
        );
        assert!(!messages.iter().any(|m| m["method"] == "window/logMessage"));
        let edited = text.replace('😀', "ZZ");
        let at = edited.rfind('x').unwrap();
        let r = request(
            &mut s,
            "textDocument/hover",
            json!({"textDocument":{"uri":u},"position":{"line":0,"character":column(&edited[..at])}}),
        );
        assert_eq!(r["result"]["contents"]["value"], "x: Int");
    }
}

#[test]
fn editor_buffer_count_and_aggregate_limits_preserve_ownership_or_stop() {
    let w = Workspace::new(&[("main.origin", "")]);
    let mut s = w.session();
    let large = " ".repeat(1_048_576);
    for n in 0..4 {
        let messages = open(&mut s, &w.uri(&format!("file{n}.origin")), &large, 1);
        assert!(!messages.iter().any(|m| m["method"] == "window/logMessage"));
    }
    let over = w.uri("over.origin");
    let messages = open(&mut s, &over, " ", 1);
    assert!(messages.iter().any(|m| m["method"] == "window/logMessage"));
    assert_eq!(
        query(&mut s, "textDocument/hover", &w.uri("main.origin"), "", 0)["error"]["code"],
        -32803
    );
    notify(
        &mut s,
        "textDocument/didClose",
        json!({"textDocument":{"uri":over}}),
    );
    assert!(
        query(&mut s, "textDocument/hover", &w.uri("main.origin"), "", 0)
            .get("error")
            .is_none()
    );
    let mut s = w.session();
    for n in 0..64 {
        open(&mut s, &w.uri(&format!("empty{n}.origin")), "", 1);
    }
    assert_eq!(s.exit_code(), None);
    let messages = open(&mut s, &w.uri("extra.origin"), "", 1);
    assert_eq!(s.exit_code(), Some(1));
    assert!(messages.iter().any(|m| m["method"] == "window/logMessage"));
}

#[test]
fn closed_dependency_changes_are_rechecked_and_local_same_names_stay_separate() {
    let main = "import \"lib.origin\" as a;fn first(x:Int)->Int{return x;}fn second(x:Int)->Int{return x;}print(a.f());";
    let w = Workspace::new(&[
        ("main.origin", main),
        ("lib.origin", "fn f()->Int{return 1;}"),
    ]);
    let mut s = w.session();
    let u = w.uri("main.origin");
    let at = main.find("x;}").unwrap();
    let r = query(&mut s, "textDocument/references", &u, main, at);
    assert_eq!(r["result"].as_array().unwrap().len(), 2);
    assert!(
        r["result"]
            .as_array()
            .unwrap()
            .iter()
            .all(|loc| loc["range"]["start"]["character"].as_u64().unwrap()
                < main.find("fn second").unwrap() as u64)
    );
    let at = main.rfind("f()").unwrap();
    assert_eq!(
        query(&mut s, "textDocument/hover", &u, main, at)["result"]["contents"]["value"],
        "fn f() -> Int"
    );
    fs::write(
        w.root.join("lib.origin"),
        "// new\nfn f()->Bool{return true;}",
    )
    .unwrap();
    assert_eq!(
        query(&mut s, "textDocument/hover", &u, main, at)["result"]["contents"]["value"],
        "fn f() -> Bool"
    );
    assert_eq!(
        query(&mut s, "textDocument/definition", &u, main, at)["result"]["range"]["start"]["line"],
        1
    );
}

#[test]
fn change_batch_count_and_position_work_are_bounded_before_commit() {
    let w = Workspace::new(&[("main.origin", "")]);
    let u = w.uri("main.origin");
    let mut s = w.session();
    open(&mut s, &u, "", 1);
    let empty = json!({"range":{"start":{"line":0,"character":0},"end":{"line":0,"character":0}},"text":""});
    let messages = notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":2},"contentChanges":vec![empty.clone();1024]}),
    );
    assert!(!messages.iter().any(|m| m["method"] == "window/logMessage"));
    let messages = notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":3},"contentChanges":vec![empty.clone();1025]}),
    );
    assert!(messages.iter().any(|m| m["method"] == "window/logMessage"));
    let large = " ".repeat(1_048_576);
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":3},"contentChanges":[{"text":large}]}),
    );
    let messages = notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":4},"contentChanges":vec![empty;17]}),
    );
    assert!(messages.iter().any(|m| {
        m["method"] == "window/logMessage"
            && m["params"]["message"]
                .as_str()
                .unwrap()
                .contains("position work")
    }));
    assert_eq!(
        query(&mut s, "textDocument/hover", &u, "", 0)["error"]["code"],
        -32803
    );
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":4},"contentChanges":[{"text":""}]}),
    );
    assert!(
        query(&mut s, "textDocument/hover", &u, "", 0)
            .get("error")
            .is_none()
    );
}

#[test]
#[cfg(windows)]
#[ignore = "managed Windows sandbox denies junction creation; run explicitly on a host allowing local reparse points"]
fn junction_alias_keeps_unsaved_module_identity_and_root_escape_is_rejected() {
    use std::os::windows::process::CommandExt;
    let w = Workspace::new(&[]);
    let root = w.root.join("project");
    let actual = root.join("actual");
    let outside = w.root.join("outside");
    fs::create_dir_all(&actual).unwrap();
    fs::create_dir_all(&outside).unwrap();
    let main = "import \"alias/lib.origin\" as a;print(a.f());";
    fs::write(root.join("main.origin"), main).unwrap();
    fs::write(actual.join("lib.origin"), "fn f()->Int{return 1;}").unwrap();
    fs::write(outside.join("lib.origin"), "fn f()->Int{return 9;}").unwrap();
    for (name, target) in [("alias", &actual), ("escape", &outside)] {
        let link = uri::to_path(&uri::from_path(&root.join(name)).unwrap()).unwrap();
        let target = uri::to_path(&uri::from_path(target).unwrap()).unwrap();
        let output = Command::new("cmd.exe")
            .args(["/c", "mklink", "/J"])
            .arg(link)
            .arg(target)
            .creation_flags(0x08000000)
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    let mut s = Session::default();
    request(
        &mut s,
        "initialize",
        json!({"rootUri":uri::from_path(&root).unwrap(),"capabilities":{}}),
    );
    let alias_uri = uri::from_path(&root.join("alias/lib.origin")).unwrap();
    let edited = "// unsaved\nfn f()->Int{return 42;}";
    open(&mut s, &alias_uri, edited, 1);
    let r = query(
        &mut s,
        "textDocument/definition",
        &uri::from_path(&root.join("main.origin")).unwrap(),
        main,
        main.find("f()").unwrap(),
    );
    assert_eq!(r["result"]["uri"], alias_uri);
    assert_eq!(r["result"]["range"]["start"]["line"], 1);
    assert!(
        uri::relative(
            &fs::canonicalize(&root).unwrap(),
            &uri::from_path(&root.join("escape/lib.origin")).unwrap()
        )
        .is_err()
    );
    fs::write(
        root.join("main.origin"),
        "import \"escape/lib.origin\" as a;print(a.f());",
    )
    .unwrap();
    assert!(project::load(root.join("main.origin")).is_err());
}

#[test]
fn limits_reject_oversized_buffers_unknown_documents_and_invalid_rpc_without_panicking() {
    let w = Workspace::new(&[("main.origin", "")]);
    let mut s = w.session();
    let u = w.uri("main.origin");
    let messages = open(&mut s, &u, &" ".repeat(1_048_577), 1);
    assert!(messages.iter().any(|m| m["method"] == "window/logMessage"));
    assert_eq!(
        query(&mut s, "textDocument/hover", &u, "", 0)["error"]["code"],
        -32803
    );
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":2},"contentChanges":[{"text":""}]}),
    );
    assert_eq!(
        request(
            &mut s,
            "textDocument/hover",
            json!({"textDocument":{"uri":"https://invalid"},"position":{"line":0,"character":0}})
        )["error"]["code"],
        -32602
    );
    assert_eq!(
        s.handle(json!({"jsonrpc":"2.0","id":null,"method":"shutdown"}))[0]["error"]["code"],
        -32600
    );
    assert_eq!(s.handle(json!([]))[0]["error"]["code"], -32600);
    assert_eq!(
        request(
            &mut s,
            "textDocument/definition",
            json!({"textDocument":{"uri":u},"position":{"line":-1,"character":0}})
        )["error"]["code"],
        -32602
    );
}

#[test]
fn bundled_io_navigation_exposes_read_only_virtual_source_and_blocks_library_edits() {
    use origin_lang::stdlib;
    let source = "import \"std:io\" as io; let result=io.read_text(\"input\");";
    let w = Workspace::new(&[("main.origin", source)]);
    let mut s = w.session();
    let virtual_document = request(
        &mut s,
        "origin/virtualDocument",
        json!({"uri":stdlib::IO_URI}),
    );
    assert_eq!(virtual_document["result"]["text"], stdlib::IO_SOURCE);
    assert_eq!(virtual_document["result"]["readOnly"], true);
    let definition = query(
        &mut s,
        "textDocument/definition",
        &w.uri("main.origin"),
        source,
        source.find("read_text").unwrap(),
    );
    assert_eq!(definition["result"]["uri"], stdlib::IO_URI);
    assert_eq!(
        definition["result"]["range"]["start"],
        point(
            stdlib::IO_SOURCE,
            stdlib::IO_SOURCE.find("read_text").unwrap()
        )
    );
    let references = query(
        &mut s,
        "textDocument/references",
        stdlib::IO_URI,
        stdlib::IO_SOURCE,
        stdlib::IO_SOURCE.find("read_text").unwrap(),
    );
    assert_eq!(references["result"].as_array().unwrap().len(), 2);
    let rename = query(
        &mut s,
        "textDocument/prepareRename",
        &w.uri("main.origin"),
        source,
        source.find("read_text").unwrap(),
    );
    assert_eq!(rename["error"]["code"], -32803);
    assert!(
        open(&mut s, stdlib::IO_URI, "corrupt", 1)
            .iter()
            .any(|m| m["method"] == "window/logMessage")
    );
    let again = request(
        &mut s,
        "origin/virtualDocument",
        json!({"uri":stdlib::IO_URI}),
    );
    assert_eq!(again["result"]["text"], stdlib::IO_SOURCE);
    assert!(
        query(
            &mut s,
            "textDocument/hover",
            &w.uri("main.origin"),
            source,
            source.find("read_text").unwrap()
        )["error"]
            .is_null()
    );
    let formatting = request(
        &mut s,
        "textDocument/formatting",
        json!({"textDocument":{"uri":stdlib::IO_URI},"options":{"tabSize":4,"insertSpaces":true}}),
    );
    assert_eq!(formatting["error"]["code"], -32803);
    assert_eq!(
        request(
            &mut s,
            "origin/virtualDocument",
            json!({"uri":"origin-stdlib:/unknown"})
        )["error"]["code"],
        -32602
    );
}

#[test]
fn generic_parameter_navigation_hover_and_versioned_rename_share_checked_source() {
    let main = "import \"lib.origin\" as lib; print(lib.wrap(3).value);";
    let library =
        "// বাংলা😀\r\nrecord Box<T>{value:T} fn wrap<U>(x:U)->Box<U>{return Box::<U>(value:x);}";
    let w = Workspace::new(&[("main.origin", main), ("lib.origin", library)]);
    let mut session = w.session();
    let uri = w.uri("lib.origin");
    open(&mut session, &uri, library, 7);
    let declaration = library.find("<U>").unwrap() + 1;
    let reference = library.find("x:U").unwrap() + 2;
    let definition = query(
        &mut session,
        "textDocument/definition",
        &uri,
        library,
        reference,
    );
    assert_eq!(definition["result"]["uri"], uri);
    assert_eq!(
        definition["result"]["range"]["start"],
        point(library, declaration)
    );
    let hover = query(
        &mut session,
        "textDocument/hover",
        &uri,
        library,
        library.find("wrap<").unwrap(),
    );
    assert!(
        hover["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("fn wrap<U>(U) -> lib.origin::Box<U>")
    );
    let preview = request(
        &mut session,
        "textDocument/rename",
        json!({"textDocument":{"uri":uri},"position":point(library,reference),"newName":"Element"}),
    );
    let changes = preview["result"]["documentChanges"].as_array().unwrap();
    assert_eq!(changes.len(), 1);
    assert_eq!(changes[0]["textDocument"]["version"], 7);
    assert_eq!(changes[0]["edits"].as_array().unwrap().len(), 4);
}

#[test]
fn propagation_hover_definition_and_readonly_result_source_use_synchronized_overlays() {
    let disk = "import \"std:result\" as r;fn f()->r.Result<Int,Text>{return r.ok(3);}print(f());";
    let overlay = "// বাংলা😀\r\nimport \"std:result\" as r;fn f()->r.Result<Int,Text>{let x=r.ok(3)?;return r.ok(x);}print(f());";
    let w = Workspace::new(&[("main.origin", disk)]);
    let mut s = w.session();
    let u = w.uri("main.origin");
    open(&mut s, &u, overlay, 4);
    let question = overlay.find('?').unwrap();
    let hover = query(&mut s, "textDocument/hover", &u, overlay, question);
    assert_eq!(
        hover["result"]["contents"]["value"],
        "? value: Int\nerror: Text\nreturns from f: std:result::Result<Int, Text>"
    );
    let definition = query(&mut s, "textDocument/definition", &u, overlay, question);
    assert_eq!(definition["result"]["uri"], origin_lang::stdlib::RESULT_URI);
    let source = request(
        &mut s,
        "origin/virtualDocument",
        json!({"uri":origin_lang::stdlib::RESULT_URI}),
    );
    assert_eq!(source["result"]["text"], origin_lang::stdlib::RESULT_SOURCE);
    assert_eq!(source["result"]["readOnly"], true);
    let rename = request(
        &mut s,
        "textDocument/rename",
        json!({"textDocument":{"uri":u},"position":point(overlay,question),"newName":"Different"}),
    );
    assert_eq!(rename["error"]["code"], -32803);
    let formatting = request(
        &mut s,
        "textDocument/formatting",
        json!({"textDocument":{"uri":origin_lang::stdlib::RESULT_URI},"options":{"tabSize":4,"insertSpaces":true}}),
    );
    assert_eq!(formatting["error"]["code"], -32803);
    let opened = open(
        &mut s,
        origin_lang::stdlib::RESULT_URI,
        origin_lang::stdlib::RESULT_SOURCE,
        1,
    );
    assert!(opened.iter().any(|m| m["method"] == "window/logMessage"));
    assert_eq!(
        std::fs::read_to_string(w.root.join("main.origin")).unwrap(),
        disk
    );
}
#[test]
fn propagation_contract_rename_rejects_unsynchronized_or_stale_editor_sources() {
    let source = "import \"std:result\" as r;fn f()->r.Result<Int,Text>{let x=r.ok(3)?;return r.ok(x);}print(f());";
    let w = Workspace::new(&[("main.origin", source)]);
    let mut s = w.session();
    let u = w.uri("main.origin");
    open(&mut s, &u, source, 1);
    let renamed = request(
        &mut s,
        "textDocument/rename",
        json!({"textDocument":{"uri":u},"position":point(source,source.find("x=r").unwrap()),"newName":"value"}),
    );
    assert_eq!(
        renamed["result"]["documentChanges"][0]["textDocument"]["version"],
        1
    );
    assert_eq!(
        renamed["result"]["documentChanges"][0]["edits"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":1},"contentChanges":[{"text":source}]}),
    );
    assert_eq!(
        query(
            &mut s,
            "textDocument/hover",
            &u,
            source,
            source.find('?').unwrap()
        )["error"]["code"],
        -32803
    );
}

#[test]
fn opaque_authority_navigation_bootstrap_hover_and_virtual_source_are_readonly() {
    let source = "// বাংলা😀\r\nimport \"std:fs\" as fs;import \"std:result\" as r;import \"std:io\" as io;fn read(root:fs.ReadDir)->r.Result<Text,io.Error>{return fs.read_text(root,\"input\");}let result=fs.read_root();r.discard(result);";
    let w = Workspace::new(&[("main.origin", source)]);
    let mut s = w.session();
    let u = w.uri("main.origin");
    open(&mut s, &u, source, 3);
    let definition = query(
        &mut s,
        "textDocument/definition",
        &u,
        source,
        source.find("ReadDir").unwrap(),
    );
    assert_eq!(definition["result"]["uri"], origin_lang::stdlib::FS_URI);
    let hover = query(
        &mut s,
        "textDocument/hover",
        &u,
        source,
        source.find("read_root").unwrap(),
    );
    assert!(
        hover["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("entry only: acquire authority here")
    );
    let virtual_source = request(
        &mut s,
        "origin/virtualDocument",
        json!({"uri":origin_lang::stdlib::FS_URI}),
    );
    assert_eq!(
        virtual_source["result"]["text"],
        origin_lang::stdlib::FS_SOURCE
    );
    assert_eq!(virtual_source["result"]["readOnly"], true);
    let rename = request(
        &mut s,
        "textDocument/rename",
        json!({"textDocument":{"uri":u},"position":point(source,source.find("ReadDir").unwrap()),"newName":"Fake"}),
    );
    assert_eq!(rename["error"]["code"], -32803);
}
#[test]
fn unsaved_helper_bootstrap_is_rejected_then_repair_restores_argument_authority_effects() {
    let source = "import \"std:fs\" as fs;import \"std:result\" as r;import \"std:io\" as io;fn read(root:fs.ReadDir)->r.Result<Text,io.Error>{return fs.read_text(root,\"input\");}";
    let w = Workspace::new(&[("main.origin", source)]);
    let mut s = w.session();
    let u = w.uri("main.origin");
    open(&mut s, &u, source, 1);
    let original = request(&mut s, "origin/effects", json!({}));
    assert!(
        original["result"]["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .flat_map(|n| n["sites"].as_array().unwrap())
            .any(|site| site["authority"] == "argument")
    );
    let broken = source.replace(
        "return fs.read_text(root,\"input\");",
        "let leaked=fs.read_root();return fs.read_text(root,\"input\");",
    );
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":2},"contentChanges":[{"text":broken}]}),
    );
    assert_eq!(
        request(&mut s, "origin/effects", json!({}))["error"]["code"],
        -32803
    );
    notify(
        &mut s,
        "textDocument/didChange",
        json!({"textDocument":{"uri":u,"version":3},"contentChanges":[{"text":source}]}),
    );
    assert_eq!(
        request(&mut s, "origin/effects", json!({}))["result"],
        original["result"]
    );
}
