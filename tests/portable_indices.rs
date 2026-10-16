//! Fixed-width language index semantics and precise failure/cost ordering.
//! These tests use no filesystem grants and also run without native-host.
use origin_lang::{
    compile,
    diagnostic::{Diagnostic, Span},
    execution::Metrics,
    host_io::IoHost,
    ir::VmLimits,
    native_runtime::{self as native, *},
};

const HUGE: [i64; 3] = [u32::MAX as i64, u32::MAX as i64 + 1, i64::MAX];
const SITE: Span = Span { start: 0, end: 0 };

fn logical(mut metrics: Metrics) -> Metrics {
    metrics.elapsed_ns = 0;
    metrics
}

fn checked_failure(source: &str, code: &str, message: &str) -> Metrics {
    let compilation = compile(source).unwrap_or_else(|e| panic!("{source}: {e:?}"));
    let ir = compilation.lower_ir().unwrap();
    ir.validate().unwrap();
    let ast = compilation.run_measured();
    let expected = ast.result.unwrap_err();
    assert_eq!(
        (expected.code.as_str(), expected.message.as_str()),
        (code, message),
        "{source}"
    );
    let metrics = logical(ast.metrics);
    let reference = ir.run_reference_measured_with_io(&mut IoHost::default());
    assert_eq!(
        reference.result.unwrap_err().diagnostic,
        expected,
        "{source}"
    );
    assert_eq!(logical(reference.metrics), metrics, "{source}");
    let vm = ir.run_measured_with_io(&mut IoHost::default(), VmLimits::default());
    assert_eq!(vm.result.unwrap_err().diagnostic, expected, "{source}");
    assert_eq!(logical(vm.metrics), metrics, "{source}");
    metrics
}

#[test]
fn large_list_and_text_indices_have_the_same_cost_and_error_as_small_out_of_bounds_indices() {
    for (template, message) in [
        ("print([7][INDEX]);", "List index is out of bounds"),
        (
            "let items=[7];print(items[INDEX]);",
            "List index is out of bounds",
        ),
        ("print(\"A🧪\"[INDEX]);", "Text index is out of bounds"),
        (
            "let text=\"A🧪\";print(text[INDEX]);",
            "Text index is out of bounds",
        ),
    ] {
        let ordinary = checked_failure(&template.replace("INDEX", "2"), "E0310", message);
        for index in HUGE {
            let actual = checked_failure(
                &template.replace("INDEX", &index.to_string()),
                "E0310",
                message,
            );
            assert_eq!(actual, ordinary, "{template}, {index}");
        }
    }
    checked_failure(
        "print(\"A🧪\"[-1]);",
        "E0310",
        "index must be nonnegative and addressable",
    );
}

#[test]
fn slice_bounds_preserve_text_work_and_endpoint_failure_precedence() {
    for template in [
        "print(slice([1,2],INDEX,0));",
        "print(slice([1,2],0,INDEX));",
        "print(slice(\"A🧪\",INDEX,0));",
        "print(slice(\"A🧪\",0,INDEX));",
    ] {
        let ordinary = checked_failure(
            &template.replace("INDEX", "3"),
            "E0311",
            "slice requires 0 <= start <= end <= length",
        );
        for index in HUGE {
            let actual = checked_failure(
                &template.replace("INDEX", &index.to_string()),
                "E0311",
                "slice requires 0 <= start <= end <= length",
            );
            assert_eq!(actual, ordinary, "{template}, {index}");
        }
    }
    for index in HUGE {
        checked_failure(
            &format!("print(slice(\"A🧪\",{index},-1));"),
            "E0310",
            "index must be nonnegative and addressable",
        );
        checked_failure(
            &format!("print(slice(\"A🧪\",{index},1/0));"),
            "E0304",
            "division by zero",
        );
    }
}

#[test]
fn failed_earlier_projection_prevents_later_projection_and_rhs_calls() {
    for index in HUGE {
        let source = format!(
            "fn later()->Int{{return 0;}}fn rhs()->Int{{return 9;}}var a=[[1]];a[{index}][later()]=rhs();"
        );
        let metrics = checked_failure(&source, "E0310", "List index is out of bounds");
        assert_eq!(metrics.named_calls, 0);
        let source = format!(
            "fn later()->Int{{return {index};}}fn rhs()->Int{{return 9;}}var a=[[1]];a[0][later()]=rhs();"
        );
        let metrics = checked_failure(&source, "E0310", "List index is out of bounds");
        assert_eq!(metrics.named_calls, 1);
        let source = format!("fn later()->Int{{return 0;}}let a=[[1]];print(a[{index}][later()]);");
        assert_eq!(
            checked_failure(&source, "E0310", "List index is out of bounds").named_calls,
            0
        );
    }
}

fn text_index(m: &mut Machine<'_>, _: &mut Frame) -> Outcome {
    let text = m.text("A🧪", SITE)?;
    let index = m.int(i64::MAX, SITE)?;
    m.index(m.owned_access(text), index, SITE, SITE)?;
    Ok(Flow::Next)
}
fn negative_text_index(m: &mut Machine<'_>, _: &mut Frame) -> Outcome {
    let text = m.text("A🧪", SITE)?;
    let index = m.int(-1, SITE)?;
    m.index(m.owned_access(text), index, SITE, SITE)?;
    Ok(Flow::Next)
}
fn list_index(m: &mut Machine<'_>, _: &mut Frame) -> Outcome {
    let item = m.int(7, SITE)?;
    let list = m.list(vec![item], SITE)?;
    let index = m.int(i64::MAX, SITE)?;
    m.index(m.owned_access(list), index, SITE, SITE)?;
    Ok(Flow::Next)
}
fn text_slice(m: &mut Machine<'_>, _: &mut Frame) -> Outcome {
    let text = m.text("A🧪", SITE)?;
    let start = m.int(0, SITE)?;
    let end = m.int(i64::MAX, SITE)?;
    m.charge("slice".len(), SITE)?;
    m.intrinsic(Intrinsic::Slice, vec![text, start, end], SITE)?;
    Ok(Flow::Next)
}
fn large_index(m: &mut Machine<'_>, _: &Frame) -> ValueResult {
    m.int(i64::MAX, SITE)
}
fn later_expression(m: &mut Machine<'_>, _: &Frame) -> ValueResult {
    m.call_named(1, vec![], SITE)
}
fn later_call(m: &mut Machine<'_>, _: &mut Frame) -> Outcome {
    Ok(Flow::Return(m.int(0, SITE)?))
}
fn assign_index(m: &mut Machine<'_>, f: &mut Frame) -> Outcome {
    let item = m.int(1, SITE)?;
    let row = m.list(vec![item], SITE)?;
    let list = m.list(vec![row], SITE)?;
    m.bind(f, 0, list, SITE)?;
    m.assign(
        f,
        0,
        &[
            Projection::Index {
                expression: large_index,
                span: SITE,
            },
            Projection::Index {
                expression: later_expression,
                span: SITE,
            },
        ],
        later_expression,
        SITE,
        SITE,
    )?;
    Ok(Flow::Next)
}
macro_rules! program {
    ($name:ident, $body:ident, $slots:expr) => {
        static $name: Program = Program {
            abi: 2,
            entry: 0,
            script: 0,
            sources: &[Source {
                path: "portable-indices.origin",
                text: "",
            }],
            functions: &[
                Function {
                    kind: Kind::Script,
                    name: "<script>",
                    slots: $slots,
                    parameters: &[],
                    captures: &[],
                    entry_only: false,
                    body: $body,
                    span: SITE,
                },
                Function {
                    kind: Kind::Named,
                    name: "later",
                    slots: &[],
                    parameters: &[],
                    captures: &[],
                    entry_only: false,
                    body: later_call,
                    span: SITE,
                },
            ],
        };
    };
}
program!(TEXT, text_index, &[]);
program!(NEGATIVE_TEXT, negative_text_index, &[]);
program!(LIST, list_index, &[]);
program!(SLICE, text_slice, &[]);
program!(ASSIGN, assign_index, &[Slot { name: "a" }]);

fn bridge_failure(program: &'static Program, code: &str, message: &str) -> (Diagnostic, Metrics) {
    let run = native::run(program, &mut IoHost::default(), VmLimits::default());
    let error = run.result.unwrap_err();
    assert_eq!(error.path, "portable-indices.origin");
    assert_eq!(
        (
            error.diagnostic.code.as_str(),
            error.diagnostic.message.as_str()
        ),
        (code, message)
    );
    (error.diagnostic, logical(run.metrics))
}

#[test]
fn compiled_bridge_charges_text_before_positive_bounds_failure_and_after_negative_validation() {
    let (_, positive) = bridge_failure(&TEXT, "E0310", "Text index is out of bounds");
    let (_, negative) = bridge_failure(
        &NEGATIVE_TEXT,
        "E0310",
        "index must be nonnegative and addressable",
    );
    // Text construction 32+5, Int construction 32; positive indexing also
    // charges all five UTF-8 bytes, while negative validation precedes scanning.
    assert_eq!(positive.value_work, 74);
    assert_eq!(negative.value_work, 69);
    assert_eq!(
        bridge_failure(&LIST, "E0310", "List index is out of bounds")
            .1
            .value_work,
        128
    );
    // Text 37, two Ints 64, intrinsic name 5, character-count byte work 5.
    assert_eq!(
        bridge_failure(
            &SLICE,
            "E0311",
            "slice requires 0 <= start <= end <= length"
        )
        .1
        .value_work,
        111
    );
    assert_eq!(
        bridge_failure(&ASSIGN, "E0310", "List index is out of bounds")
            .1
            .named_calls,
        0
    );
}

#[test]
fn ordinary_unicode_indices_slices_and_nested_updates_still_succeed() {
    let source = "var a=[[1,2],[3,4]];a[1][0]=9;print(a);print(\"A🧪ব\"[1]);print(slice(\"A🧪ব\",1,3));print(slice(a,0,1));";
    let checked = compile(source).unwrap();
    let expected = vec!["[[1, 2], [9, 4]]", "🧪", "🧪ব", "[[1, 2]]"];
    assert_eq!(checked.run().unwrap(), expected);
    assert_eq!(checked.lower_ir().unwrap().run().unwrap(), expected);
}
