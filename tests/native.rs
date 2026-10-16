use origin_lang::{compile, native::Limits, project};
use std::path::Path;
#[test]
fn compiled_frame_capacity_is_inclusive_and_reused() {
    use origin_lang::{diagnostic::Span, host_io::IoHost, ir::VmLimits, native_runtime::*};
    const SPAN: Span = Span { start: 0, end: 0 };
    fn script(m: &mut Machine<'_>, f: &mut Frame) -> Outcome {
        m.block(f, SPAN, &[], |m, _| {
            m.call_named(1, vec![], SPAN)?;
            m.call_named(1, vec![], SPAN)?;
            Ok(Flow::Next)
        })
    }
    fn callee(m: &mut Machine<'_>, f: &mut Frame) -> Outcome {
        m.block(f, SPAN, &[], |m, _| Ok(Flow::Return(m.unit())))
    }
    static PROGRAM: Program = Program {
        abi: 2,
        entry: 0,
        script: 0,
        sources: &[Source {
            path: "main.origin",
            text: "",
        }],
        functions: &[
            Function {
                kind: Kind::Script,
                name: "<script>",
                slots: &[Slot { name: "a" }, Slot { name: "b" }],
                parameters: &[],
                captures: &[],
                entry_only: false,
                body: script,
                span: SPAN,
            },
            Function {
                kind: Kind::Named,
                name: "f",
                slots: &[Slot { name: "a" }, Slot { name: "b" }, Slot { name: "c" }],
                parameters: &[],
                captures: &[],
                entry_only: false,
                body: callee,
                span: SPAN,
            },
        ],
    };
    let exact = run(&PROGRAM, &mut IoHost::default(), VmLimits { live_slots: 5 });
    assert!(exact.result.is_ok());
    assert_eq!(exact.frames.peak_slots, 5);
    assert_eq!(exact.metrics.named_calls, 2);
    let lower = run(&PROGRAM, &mut IoHost::default(), VmLimits { live_slots: 4 });
    assert_eq!(lower.result.unwrap_err().diagnostic.code, "E0320");
    assert_eq!(lower.frames.peak_slots, 2);
    let root = run(&PROGRAM, &mut IoHost::default(), VmLimits { live_slots: 1 });
    assert_eq!(root.result.unwrap_err().diagnostic.code, "E0320");
    assert_eq!(root.frames.peak_slots, 0);
}
#[test]
fn emission_is_deterministic_and_capacity_is_inclusive() {
    let ir = compile("fn double(n:Int)->Int{return n*2;}print(double(21));")
        .unwrap()
        .lower_ir()
        .unwrap();
    let emitted = ir.emit_native().unwrap();
    let size = emitted.rust_source.len();
    assert_eq!(
        ir.emit_native_with_limits(Limits {
            source_bytes: Limits::default().source_bytes + 1
        })
        .unwrap_err()
        .diagnostic
        .code,
        "E0801"
    );
    assert_eq!(emitted.schema_version, "origin.native/0.2");
    assert_eq!(emitted.rust_source, ir.emit_native().unwrap().rust_source);
    assert!(
        ir.emit_native_with_limits(Limits { source_bytes: size })
            .is_ok()
    );
    for limit in [0, 1, size - 1] {
        let error = ir
            .emit_native_with_limits(Limits {
                source_bytes: limit,
            })
            .unwrap_err();
        assert_eq!(error.diagnostic.code, "E0801");
        assert_eq!(error.diagnostic.span.start, 0);
    }
    assert!(!emitted.rust_source.contains("run_reference"));
    assert!(!emitted.rust_source.contains("Operation::"));
    assert!(!emitted.rust_source.contains("execute_ir"));
}
#[test]
fn literals_and_embedded_sources_are_rust_escaped() {
    let source = "// 🧪 বাংলা \" } fn injected(){}\nprint(\"বাংলা 🧪 \\\" \\\\ \\n\");";
    let emitted = compile(source)
        .unwrap()
        .lower_ir()
        .unwrap()
        .emit_native()
        .unwrap();
    assert!(emitted.rust_source.contains("\\u{1f9ea}"));
    assert!(emitted.rust_source.contains("\\\""));
    assert!(!emitted.rust_source.contains("// 🧪"));
    assert!(emitted.rust_source.contains("fn e_"));
}
#[test]
fn every_admitted_example_has_native_lowering() {
    fn visit(path: &Path, count: &mut usize) {
        for entry in std::fs::read_dir(path).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                visit(&path, count);
            } else if path.extension().is_some_and(|s| s == "origin")
                && let Ok(c) = project::load(&path)
            {
                let artifact = c.lower_ir().unwrap().emit_native().unwrap();
                assert!(
                    artifact.rust_source.contains("static PROGRAM:"),
                    "{}",
                    path.display()
                );
                assert!(artifact.rust_source.len() <= artifact.limits.source_bytes);
                *count += 1;
            }
        }
    }
    let mut count = 0;
    visit(Path::new("examples"), &mut count);
    assert!(count >= 25);
}
