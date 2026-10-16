//! The Wasm mode changes the entry shell, never the checked operation bodies.
use origin_lang::{compile, native::Limits, wasm};

#[test]
fn full_checked_bodies_and_program_are_shared_with_native_source() {
    let source = include_str!("../experiments/value-representation/closure-snapshot.origin");
    let checked = compile(source).unwrap().lower_ir().unwrap();
    let native = checked.emit_native().unwrap();
    let guest = checked.emit_wasm().unwrap();
    let native_entry = "fn main(){std::process::exit(driver(&PROGRAM));}\n";
    let (native_program, native_bodies) = native.rust_source.split_once(native_entry).unwrap();
    let (guest_program, _) = guest
        .rust_source
        .split_once("const _: () = assert!(origin_lang::wasm::TEST_HOOKS")
        .unwrap();
    assert_eq!(guest_program, native_program);
    let body = native_bodies.find("fn ").unwrap();
    let first = native_bodies[body..].lines().next().unwrap();
    assert!(guest.rust_source.ends_with(&native_bodies[body..]));
    assert_eq!(guest.rust_source.matches(first).count(), 1);
    assert!(!guest.rust_source.contains("std::process::exit"));
    assert!(!guest.rust_source.contains("fn main"));
    assert!(!guest.rust_source.contains("run_reference"));
    assert!(!guest.rust_source.contains("serde_json::from"));
    assert_eq!(guest.rust_source.matches("#[unsafe(no_mangle)]").count(), 6);
    assert_eq!(guest.schema_version, "origin.wasm/0.1");
    assert_eq!(guest.runtime_abi, "origin.native-runtime/2");
    assert_eq!(guest.host_abi, "origin.wasm-host/1");
    assert_eq!(guest.target, "wasm32-unknown-unknown");
    assert_eq!(guest.test_hooks, wasm::TEST_HOOKS);
    assert_eq!(guest.limits.response_bytes, "67108864");
}

#[test]
fn wasm_source_capacity_rejects_with_source_diagnostic_and_native_stays_unchanged() {
    let checked = compile("print(42);").unwrap().lower_ir().unwrap();
    let native = checked.emit_native().unwrap();
    assert_eq!(native.schema_version, "origin.native/0.2");
    assert!(
        native
            .rust_source
            .contains("fn main(){std::process::exit(driver(&PROGRAM));}")
    );
    assert!(!native.rust_source.contains("origin_wasm"));
    for source_bytes in [0, 16, Limits::default().source_bytes + 1] {
        let error = checked
            .emit_wasm_with_limits(Limits { source_bytes })
            .unwrap_err();
        assert_eq!(error.diagnostic.code, "E0801");
        assert!(
            error
                .diagnostic
                .message
                .starts_with("Wasm generated-source capacity")
        );
    }
}

#[test]
fn source_literals_cannot_inject_the_wasm_entry_or_a_host_import() {
    let source = "print(\"\\\"; #[unsafe(no_mangle)] origin_test checkpoint 🧪\");";
    let artifact = compile(source)
        .unwrap()
        .lower_ir()
        .unwrap()
        .emit_wasm()
        .unwrap();
    assert_eq!(
        artifact
            .rust_source
            .lines()
            .filter(|line| line.starts_with("#[unsafe(no_mangle)]"))
            .count(),
        6
    );
    assert!(!artifact.rust_source.contains("#[link(wasm_import_module"));
    assert!(artifact.rust_source.contains("\\u{1f9ea}"));
}
