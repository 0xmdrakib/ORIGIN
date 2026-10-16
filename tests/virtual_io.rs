//! Independent virtual-storage admission, ownership and engine conformance.
use origin_lang::{
    host_io::{
        CloseReason, IoError, IoHost, IoLimits, IoPolicy, MemoryLimits, MemoryVolume,
        ScopedIoBoundary, WriteStatus,
    },
    ir::VmLimits,
    project,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;

fn host(volume: &MemoryVolume, limits: IoLimits) -> IoHost {
    IoHost::with_memory(
        Some(volume.root()),
        Some(volume.root()),
        limits,
        IoPolicy::ExplicitAuthority,
    )
    .unwrap()
}

#[test]
fn bounded_raw_seeds_have_explicit_parents_and_sorted_shared_snapshots() {
    let volume = MemoryVolume::with_limits(MemoryLimits {
        entries: 4,
        bytes: 5,
    })
    .unwrap();
    assert_eq!(
        volume.seed_file("missing/file", b"x"),
        Err(IoError::NotFound)
    );
    volume.seed_directory("z").unwrap();
    volume.seed_directory("a").unwrap();
    volume.seed_file("z/raw", &[0xff, 0]).unwrap();
    let alias = volume.clone();
    alias.seed_file("a/text", b"ok").unwrap();
    assert_eq!(volume.seed_file("more", b""), Err(IoError::LimitReached));
    assert_eq!(volume.seed_directory("z"), Err(IoError::AlreadyExists));
    assert_eq!(
        volume.append_file("a/text", b"++"),
        Err(IoError::LimitReached)
    );
    alias.append_file("a/text", b"!").unwrap();
    let snapshot = volume.snapshot();
    assert_eq!(snapshot.directories, ["a", "z"]);
    assert_eq!(
        snapshot.files,
        BTreeMap::from([
            ("a/text".into(), b"ok!".to_vec()),
            ("z/raw".into(), vec![0xff, 0])
        ])
    );
    let mut io = host(&volume, IoLimits::default());
    let root = io.read_authority().unwrap();
    assert_eq!(io.read_text_at(&root, "z/raw"), Err(IoError::InvalidUtf8));
    assert_eq!(io.report().bytes_read, 2);
    assert_eq!(io.read_text_at(&root, "z"), Err(IoError::InvalidPath));
    assert!(
        MemoryVolume::with_limits(MemoryLimits {
            entries: 1025,
            bytes: 0
        })
        .is_err()
    );
    assert!(
        MemoryVolume::with_limits(MemoryLimits {
            entries: 0,
            bytes: 8 * 1_048_576 + 1
        })
        .is_err()
    );
    assert!(
        IoHost::with_memory(
            None,
            None,
            IoLimits {
                resources: 33,
                ..IoLimits::default()
            },
            IoPolicy::ExplicitAuthority
        )
        .is_err()
    );
}

#[test]
fn virtual_paths_case_and_narrowing_keep_the_portable_boundary() {
    let volume = MemoryVolume::new();
    for path in [
        "",
        "/absolute",
        "a/../b",
        "a//b",
        "./x",
        "a\\b",
        "NUL.txt",
        "LPT³",
        "a:",
        "tail.",
        "tail ",
        "bad\0name",
    ] {
        assert_eq!(
            volume.seed_file(path, b"x"),
            Err(IoError::InvalidPath),
            "{path:?}"
        );
    }
    assert_eq!(
        volume.seed_file(&"a".repeat(256), b"x"),
        Err(IoError::InvalidPath)
    );
    let too_deep = std::iter::repeat_n("a", 129).collect::<Vec<_>>().join("/");
    assert_eq!(volume.seed_directory(&too_deep), Err(IoError::InvalidPath));
    volume.seed_directory("in").unwrap();
    volume.seed_file("in/বাংলা😀.txt", b"yes").unwrap();
    volume.seed_file("in/Case", b"upper").unwrap();
    volume.seed_file("in/case", b"lower").unwrap();
    let mut io = host(&volume, IoLimits::default());
    let root = io.read_authority().unwrap();
    let child = io.narrow_read(&root, "in").unwrap();
    assert_eq!(io.read_text_at(&child, "বাংলা😀.txt").unwrap(), "yes");
    assert_eq!(io.read_text_at(&child, "Case").unwrap(), "upper");
    assert_eq!(io.read_text_at(&child, "case").unwrap(), "lower");
    assert_eq!(
        io.read_text_at(&child, "../in/Case"),
        Err(IoError::InvalidPath)
    );
    assert_eq!(io.read_text_at(&child, "in/Case"), Err(IoError::NotFound));
    let mut other = IoHost::with_memory(
        Some(volume.directory("in").unwrap()),
        None,
        IoLimits::default(),
        IoPolicy::ExplicitAuthority,
    )
    .unwrap();
    assert_eq!(
        other.read_text_at(&child, "Case"),
        Err(IoError::AuthorityDenied)
    );
    let own = other.read_authority().unwrap();
    assert_eq!(other.read_text_at(&own, "Case").unwrap(), "upper");
    let mut deep = String::new();
    for _ in 0..128 {
        if !deep.is_empty() {
            deep.push('/');
        }
        deep.push('a');
        volume.seed_directory(&deep).unwrap();
    }
    let mut scoped = IoHost::with_memory(
        None,
        Some(volume.directory(&deep).unwrap()),
        IoLimits::default(),
        IoPolicy::ExplicitAuthority,
    )
    .unwrap();
    let cap = scoped.create_authority().unwrap();
    let failure = scoped.write_text_new_at(&cap, "x", "").unwrap_err();
    assert_eq!(failure.error, IoError::InvalidPath);
    assert!(!failure.created); // narrowing cannot evade full-volume path depth
}

#[test]
fn copied_authority_shares_budgets_and_revoked_owners_always_close() {
    let volume = MemoryVolume::new();
    volume.seed_file("input", b"ok").unwrap();
    let mut io = host(
        &volume,
        IoLimits {
            operations: 3,
            authority_operations: 2,
            resources: 2,
            ..IoLimits::default()
        },
    );
    let root = io.read_authority().unwrap();
    let copy = root.clone();
    assert_eq!(root, copy);
    assert_eq!(io.read_text_at(&root, "input").unwrap(), "ok");
    let reader = io.open_read(&copy, "input").unwrap();
    let token = reader.clone();
    assert_eq!(io.read_line(&token).unwrap().text, "ok");
    io.revoke_authorities();
    assert_eq!(io.read_line(&reader), Err(IoError::LimitReached));
    assert_eq!(io.read_text_at(&root, "input"), Err(IoError::LimitReached));
    assert!(io.close_read(&reader, CloseReason::Explicit));
    assert!(!io.close_read(&token, CloseReason::Explicit));
    assert_eq!(io.report().resources.closed_handles, 1);
    assert_eq!(io.report().resources.live_handles, 0);
    assert_eq!(io.report().events.len(), 3);
    assert_eq!(io.report().unrecorded_limit_rejections, 2);
    let fresh = io.read_authority().unwrap_err();
    assert_eq!(fresh, IoError::LimitReached); // revoke consumed the second authority attempt

    let mut io = host(&volume, IoLimits::default());
    let read = io.read_authority().unwrap();
    let reader = io.open_read(&read, "input").unwrap();
    let create = io.create_authority().unwrap();
    let writer = io.open_write_new(&create, "output").unwrap();
    io.write_text(&writer, "x").unwrap();
    io.revoke_authorities();
    assert_eq!(io.read_line(&reader), Err(IoError::AuthorityDenied));
    assert_eq!(io.write_text(&writer, "y").unwrap_err().bytes, 1);
    assert_eq!(
        io.write_text_new_at(&read, "wrong", "x").unwrap_err().error,
        IoError::AuthorityDenied
    );
    assert!(io.close_read(&reader, CloseReason::Trap));
    let closed = io.close_write(&writer, CloseReason::Trap, false).unwrap();
    assert_eq!(closed.finalization.status, WriteStatus::Aborted);
    assert_eq!(volume.snapshot().files["output"], b"x");
    let new_read = io.read_authority().unwrap();
    assert_eq!(io.read_text_at(&new_read, "input").unwrap(), "ok");
}

#[test]
fn readers_preserve_prefetch_utf8_growth_and_shared_cursor_rules() {
    let volume = MemoryVolume::new();
    let text = format!("{}😀\r\nবাংলা\nlast", "a".repeat(8191));
    volume.seed_file("unicode", text.as_bytes()).unwrap();
    volume.seed_file("lines", b"one\ntwo\n").unwrap();
    volume.seed_file("growth", b"a\n").unwrap();
    let mut io = host(&volume, IoLimits::default());
    let root = io.read_authority().unwrap();
    let reader = io.open_read(&root, "unicode").unwrap();
    for expected in [
        format!("{}😀\r\n", "a".repeat(8191)),
        "বাংলা\n".into(),
        "last".into(),
    ] {
        assert_eq!(io.read_line(&reader).unwrap().text, expected);
    }
    for _ in 0..2 {
        let line = io.read_line(&reader).unwrap();
        assert!(line.end && line.text.is_empty());
    }
    assert_eq!(io.report().bytes_read, text.len() as u64);
    io.close_read(&reader, CloseReason::Explicit);

    let mut io = host(
        &volume,
        IoLimits {
            read_bytes: 8,
            ..IoLimits::default()
        },
    );
    let root = io.read_authority().unwrap();
    let a = io.open_read(&root, "lines").unwrap();
    let b = io.open_read(&root, "lines").unwrap();
    assert_eq!(io.read_line(&a).unwrap().text, "one\n");
    assert_eq!(io.report().bytes_read, 8);
    assert_eq!(io.read_line(&b), Err(IoError::LimitReached));
    assert_eq!(io.report().bytes_read, 9);
    assert_eq!(io.read_line(&a.clone()).unwrap().text, "two\n");
    assert_eq!(io.read_line(&b), Err(IoError::LimitReached));
    assert_eq!(io.report().bytes_read, 9);
    io.close_read(&a, CloseReason::Explicit);
    io.close_read(&b, CloseReason::Explicit);

    let mut io = host(
        &volume,
        IoLimits {
            file_bytes: 4,
            ..IoLimits::default()
        },
    );
    let root = io.read_authority().unwrap();
    let reader = io.open_read(&root, "growth").unwrap();
    volume.append_file("growth", b"zzzz").unwrap();
    assert_eq!(io.read_line(&reader).unwrap().text, "a\n");
    assert_eq!(io.read_line(&reader), Err(IoError::TooLarge));
    assert_eq!(io.report().bytes_read, 5);
    io.close_read(&reader, CloseReason::Explicit);
}

#[test]
fn immediate_exclusive_create_and_store_exhaustion_preserve_acknowledged_prefixes() {
    let volume = MemoryVolume::with_limits(MemoryLimits {
        entries: 2,
        bytes: 3,
    })
    .unwrap();
    let mut io = host(&volume, IoLimits::default());
    let root = io.create_authority().unwrap();
    let writer = io.open_write_new(&root, "out").unwrap();
    assert_eq!(volume.snapshot().files["out"], b"");
    let collision = io.open_write_new(&root.clone(), "out").unwrap_err();
    assert_eq!(collision.error, IoError::AlreadyExists);
    assert!(!collision.created && collision.bytes == 0);
    let failure = io.write_text(&writer, "abcdef").unwrap_err();
    assert_eq!(
        (failure.error, failure.created, failure.bytes),
        (IoError::LimitReached, true, 3)
    );
    assert_eq!(volume.snapshot().files["out"], b"abc");
    assert_eq!(io.report().bytes_written, 3);
    assert_eq!(io.write_text(&writer, "x").unwrap_err().bytes, 3);
    assert_eq!(
        io.finish_write(&writer).unwrap_err().error,
        IoError::LimitReached
    );
    assert_eq!(io.report().resources.live_handles, 1);
    let closed = io.close_write(&writer, CloseReason::Return, true).unwrap();
    assert!(!closed.missing_finish);
    assert_eq!(closed.finalization.status, WriteStatus::Failed);
    assert_eq!(io.report().resources.failed_writers, 1);

    let volume = MemoryVolume::with_limits(MemoryLimits {
        entries: 1,
        bytes: 3,
    })
    .unwrap();
    let mut io = host(&volume, IoLimits::default());
    let root = io.create_authority().unwrap();
    let failure = io.write_text_new_at(&root, "out", "abcdef").unwrap_err();
    assert_eq!(
        (failure.error, failure.created, failure.bytes),
        (IoError::LimitReached, true, 3)
    );
    assert_eq!(volume.snapshot().files["out"], b"abc");
    let failure = io.write_text_new_at(&root, "second", "").unwrap_err();
    assert!(!failure.created);

    let volume = MemoryVolume::new();
    let mut io = host(
        &volume,
        IoLimits {
            write_bytes: 3,
            ..IoLimits::default()
        },
    );
    let root = io.create_authority().unwrap();
    assert!(
        !io.write_text_new_at(&root, "no-create", "abcd")
            .unwrap_err()
            .created
    );
    assert!(!volume.snapshot().files.contains_key("no-create"));
    let writer = io.open_write_new(&root, "recover").unwrap();
    assert_eq!(io.write_text(&writer, "abcd").unwrap_err().bytes, 0);
    assert_eq!(io.write_text(&writer, "abc").unwrap(), 3); // preflight quota failure is not sticky
    assert_eq!(io.finish_write(&writer).unwrap(), 3);
    assert_eq!(
        io.finish_write(&writer).unwrap_err().error,
        IoError::AuthorityDenied
    );
    let closed = io
        .close_write(&writer, CloseReason::ScopeExit, true)
        .unwrap();
    assert_eq!(closed.finalization.status, WriteStatus::Finished);
}

#[test]
fn writer_cursor_survives_host_growth_and_only_new_bytes_consume_volume_capacity() {
    let volume = MemoryVolume::with_limits(MemoryLimits {
        entries: 2,
        bytes: 7,
    })
    .unwrap();
    let mut io = host(&volume, IoLimits::default());
    let cap = io.create_authority().unwrap();
    let writer = io.open_write_new(&cap, "out").unwrap();
    assert_eq!(io.write_text(&writer, "abc").unwrap(), 3);
    volume.append_file("out", b"TAIL").unwrap();
    assert_eq!(io.write_text(&writer, "X").unwrap(), 1);
    assert_eq!(volume.snapshot().files["out"], b"abcXAIL");
    assert_eq!(io.report().bytes_written, 4);
    // The volume is full, but the existing tail remains writable at this
    // handle's retained cursor. A host append still needs fresh storage.
    let before = volume.snapshot();
    assert_eq!(volume.append_file("out", b"!"), Err(IoError::LimitReached));
    assert_eq!(volume.snapshot(), before);
    assert_eq!(io.finish_write(&writer).unwrap(), 4);
    assert_eq!(
        io.close_write(&writer, CloseReason::Return, true)
            .unwrap()
            .finalization
            .status,
        WriteStatus::Finished
    );

    let volume = MemoryVolume::with_limits(MemoryLimits {
        entries: 1,
        bytes: 9,
    })
    .unwrap();
    let mut io = host(&volume, IoLimits::default());
    let cap = io.create_authority().unwrap();
    let writer = io.open_write_new(&cap, "out").unwrap();
    io.write_text(&writer, "abc").unwrap();
    volume.append_file("out", b"TAIL").unwrap();
    let failure = io.write_text(&writer, "1234567").unwrap_err();
    // Four overwritten bytes plus two new bytes are acknowledged; only the
    // latter consume storage. The seventh requested byte cannot be written.
    assert_eq!(
        (failure.error, failure.created, failure.bytes),
        (IoError::LimitReached, true, 9)
    );
    assert_eq!(volume.snapshot().files["out"], b"abc123456");
    assert_eq!(io.report().bytes_written, 9);
    assert_eq!(io.report().events.last().unwrap().transferred_bytes, 6);
    assert_eq!(io.write_text(&writer, "ignored").unwrap_err().bytes, 9);
    assert_eq!(volume.snapshot().files["out"], b"abc123456");
    assert_eq!(volume.append_file("out", b"!"), Err(IoError::LimitReached));
    assert_eq!(volume.snapshot().files["out"], b"abc123456");
    assert_eq!(
        io.finish_write(&writer).unwrap_err().error,
        IoError::LimitReached
    );
    let closed = io
        .close_write(&writer, CloseReason::Propagate, false)
        .unwrap();
    assert_eq!(closed.finalization.status, WriteStatus::Failed);
    assert_eq!(closed.finalization.bytes, 9);
}

#[cfg(not(target_family = "wasm"))]
#[test]
fn concurrent_hosts_share_one_atomic_exclusive_creation() {
    let volume = MemoryVolume::new();
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));
    let handles: Vec<_> = (0..2)
        .map(|_| {
            let volume = volume.clone();
            let barrier = barrier.clone();
            std::thread::spawn(move || {
                let mut io = host(&volume, IoLimits::default());
                let cap = io.create_authority().unwrap();
                barrier.wait();
                io.write_text_new_at(&cap, "only", "x")
            })
        })
        .collect();
    let outcomes: Vec<_> = handles
        .into_iter()
        .map(|thread| thread.join().unwrap())
        .collect();
    assert_eq!(outcomes.iter().filter(|value| value.is_ok()).count(), 1);
    assert_eq!(outcomes.iter().filter(|value| matches!(value, Err(failure) if failure.error == IoError::AlreadyExists && !failure.created)).count(), 1);
    assert_eq!(volume.snapshot().files["only"], b"x");
}

#[test]
fn ambient_compatibility_is_virtual_and_explicit_policy_still_denies_ambient_calls() {
    let volume = MemoryVolume::new();
    volume.seed_file("input", b"value").unwrap();
    let mut ambient = IoHost::with_memory(
        Some(volume.root()),
        Some(volume.root()),
        IoLimits::default(),
        IoPolicy::AmbientCompatible,
    )
    .unwrap();
    assert_eq!(ambient.read_text("input").unwrap(), "value");
    assert_eq!(ambient.write_text_new("output", "new").unwrap(), 3);
    assert_eq!(
        ambient.report().scoped_boundary,
        ScopedIoBoundary::VirtualDirectories
    );
    let mut explicit = host(&volume, IoLimits::default());
    assert_eq!(explicit.read_text("input"), Err(IoError::AuthorityDenied));
    assert_eq!(
        explicit.write_text_new("other", "x").unwrap_err().error,
        IoError::AuthorityDenied
    );
    assert!(!volume.snapshot().files.contains_key("other"));
}

fn metrics(mut value: Value) -> Value {
    value.as_object_mut().unwrap().remove("elapsed_ns");
    value
}

#[test]
fn the_full_existing_representation_corpus_has_exact_virtual_engine_equivalence() {
    let directory =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("experiments/value-representation");
    let inventory: Value =
        serde_json::from_slice(&std::fs::read(directory.join("cases.json")).unwrap()).unwrap();
    assert_eq!(inventory.as_array().unwrap().len(), 20);
    for case in inventory.as_array().unwrap() {
        let name = case["source"].as_str().unwrap();
        let source = std::fs::read_to_string(directory.join(name)).unwrap();
        let compilation =
            project::compile_project(name, &BTreeMap::from([(name.into(), source)])).unwrap();
        let ir = compilation.lower_ir().unwrap();
        let mut observations = Vec::new();
        for engine in 0..3 {
            let volume = MemoryVolume::new();
            let io_kind = case["io"].as_str().unwrap();
            if io_kind == "reader" {
                volume.seed_file("input.txt", b"row\n").unwrap();
            }
            let mut io = IoHost::with_memory(
                (io_kind == "reader").then(|| volume.root()),
                (io_kind == "writer").then(|| volume.root()),
                IoLimits::default(),
                IoPolicy::ExplicitAuthority,
            )
            .unwrap();
            let (result, measured) = match engine {
                0 => {
                    let run = compilation.run_measured_with_io(&mut io);
                    (
                        run.result.map_err(|error| (error.path, *error.diagnostic)),
                        run.metrics,
                    )
                }
                1 => {
                    let run = ir.run_reference_measured_with_io(&mut io);
                    (
                        run.result.map_err(|error| (error.path, error.diagnostic)),
                        run.metrics,
                    )
                }
                _ => {
                    let run = ir.run_measured_with_io(&mut io, VmLimits::default());
                    (
                        run.result.map_err(|error| (error.path, error.diagnostic)),
                        run.metrics,
                    )
                }
            };
            if case["error"].is_null() {
                assert_eq!(
                    json!(result.as_ref().unwrap()),
                    case["expected_output"],
                    "{name}, engine {engine}"
                );
            } else {
                assert_eq!(
                    result.as_ref().unwrap_err().1.code,
                    case["error"].as_str().unwrap(),
                    "{name}, engine {engine}"
                );
            }
            assert_eq!(
                io.report().resources.live_handles,
                0,
                "{name}, engine {engine}"
            );
            assert_eq!(
                io.report().resources.opened_handles,
                io.report().resources.closed_handles
            );
            if io_kind == "writer" {
                assert_eq!(volume.snapshot().files["out.txt"], b"prefix");
            }
            observations.push((
                result,
                metrics(serde_json::to_value(measured).unwrap()),
                serde_json::to_value(io.report()).unwrap(),
                volume.snapshot(),
            ));
        }
        assert_eq!(
            observations[0], observations[1],
            "{name} AST/reference mismatch"
        );
        assert_eq!(observations[0], observations[2], "{name} AST/VM mismatch");
    }
}

#[test]
fn instance_error_cleanup_preserves_preexisting_host_resources() {
    let volume = MemoryVolume::new();
    volume.seed_file("input", b"host").unwrap();
    let mut io = host(&volume, IoLimits::default());
    let cap = io.read_authority().unwrap();
    let existing = io.open_read(&cap, "input").unwrap();
    let source = r#"import "std:fs" as fs;import "std:result" as r;
match fs.read_root(){r.Result::Ok{value:root}=>{using file=fs.open_read(root,"input"){assert(false);}else error{assert(false);}}r.Result::Err{error:_}=>{assert(false);}}"#;
    let compilation = project::compile_project(
        "main.origin",
        &BTreeMap::from([("main.origin".into(), source.into())]),
    )
    .unwrap();
    assert_eq!(
        compilation
            .run_with_io(&mut io)
            .unwrap_err()
            .diagnostic
            .code,
        "E0316"
    );
    assert_eq!(io.report().resources.live_handles, 1);
    assert_eq!(io.read_line(&existing).unwrap().text, "host");
    assert!(io.close_read(&existing, CloseReason::Explicit));
    assert_eq!(
        io.report().resources.opened_handles,
        io.report().resources.closed_handles
    );
}
