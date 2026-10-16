use origin_lang::{
    diagnostic::Diagnostic,
    host_io::{IoHost, IoLimits},
    ir::{CheckedIr, VmLimits},
    project::{self, ProjectCompilation},
};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::PathBuf,
    sync::atomic::{AtomicUsize, Ordering},
};

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Case {
    name: String,
    source: String,
    expected_output: Option<Vec<String>>,
    error: Option<String>,
    io: String,
    measure: bool,
}

fn cases() -> Vec<Case> {
    let cases: Vec<Case> = serde_json::from_str(include_str!(
        "../experiments/value-representation/cases.json"
    ))
    .unwrap();
    assert_eq!(cases.len(), 20);
    let mut names = BTreeSet::new();
    for case in &cases {
        assert!(names.insert(case.name.clone()));
        assert_eq!(case.source, format!("{}.origin", case.name));
        assert_ne!(case.expected_output.is_some(), case.error.is_some());
        assert!(matches!(case.io.as_str(), "none" | "reader" | "writer"));
        assert!(!case.measure || case.expected_output.is_some() && case.io == "none");
    }
    assert_eq!(cases.iter().filter(|case| case.measure).count(), 6);
    cases
}

fn source(case: &Case) -> String {
    fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("experiments/value-representation")
            .join(&case.source),
    )
    .unwrap()
}

struct Workspace {
    root: PathBuf,
}
impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let parent =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/value-representation-tests");
        fs::create_dir_all(&parent).unwrap();
        let root = parent.join(format!(
            "case-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("input.txt"), b"row\n").unwrap();
        Self {
            root: fs::canonicalize(root).unwrap(),
        }
    }
    fn host(&self, kind: &str, limits: IoLimits) -> IoHost {
        match kind {
            "reader" => IoHost::with_explicit_limits(Some(&self.root), None, limits),
            "writer" => IoHost::with_explicit_limits(None, Some(&self.root), limits),
            _ => unreachable!(),
        }
        .unwrap()
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        let parent = fs::canonicalize(
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("artifacts/value-representation-tests"),
        )
        .unwrap();
        let target = fs::canonicalize(&self.root).unwrap();
        assert_eq!(target.parent(), Some(parent.as_path()));
        assert!(
            target
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("case-")
        );
        fs::remove_dir_all(target).unwrap();
    }
}

#[derive(Debug, PartialEq)]
struct Snapshot {
    result: Result<Vec<String>, (String, Diagnostic)>,
    metrics: Value,
    io: Value,
}

fn snapshot(
    compiled: &ProjectCompilation,
    ir: &CheckedIr,
    engine: &str,
    host: &mut IoHost,
) -> Snapshot {
    let (result, metrics) = match engine {
        "ast" => {
            let run = compiled.run_measured_with_io(host);
            (
                run.result.map_err(|error| (error.path, *error.diagnostic)),
                run.metrics,
            )
        }
        "reference" => {
            let run = ir.run_reference_measured_with_io(host);
            (
                run.result.map_err(|error| (error.path, error.diagnostic)),
                run.metrics,
            )
        }
        "vm" => {
            let run = ir.run_measured_with_io(host, VmLimits::default());
            (
                run.result.map_err(|error| (error.path, error.diagnostic)),
                run.metrics,
            )
        }
        _ => unreachable!(),
    };
    let mut metrics = serde_json::to_value(metrics).unwrap();
    metrics.as_object_mut().unwrap().remove("elapsed_ns");
    Snapshot {
        result,
        metrics,
        io: serde_json::to_value(host.report()).unwrap(),
    }
}

fn close_reasons(snapshot: &Snapshot) -> Vec<&str> {
    snapshot.io["resources"]["events"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|event| event["reason"].as_str())
        .collect()
}

fn assert_same(
    case: &Case,
    text: &str,
    limits: IoLimits,
    expected_override: Option<&[String]>,
) -> Snapshot {
    let compiled = project::compile_project(
        &case.source,
        &BTreeMap::from([(case.source.clone(), text.to_owned())]),
    )
    .unwrap_or_else(|error| panic!("{}: {error:?}", case.name));
    let ir = compiled.lower_ir().unwrap();
    ir.validate().unwrap();
    let mut baseline = None;
    for engine in ["ast", "reference", "vm"] {
        let workspace = (case.io != "none").then(Workspace::new);
        let mut host = workspace
            .as_ref()
            .map_or_else(IoHost::default, |tree| tree.host(&case.io, limits));
        let observed = snapshot(&compiled, &ir, engine, &mut host);
        if let Some(expected) = expected_override.or(case.expected_output.as_deref()) {
            assert_eq!(
                observed.result.as_ref().unwrap(),
                expected,
                "{} {engine}",
                case.name
            );
        } else {
            let (path, diagnostic) = observed.result.as_ref().unwrap_err();
            assert_eq!(path, &case.source);
            assert_eq!(Some(diagnostic.code.as_str()), case.error.as_deref());
            assert!(diagnostic.span.start < diagnostic.span.end);
            assert!(diagnostic.span.end <= text.len());
        }
        assert_eq!(host.report().resources.live_handles, 0);
        if let Some(tree) = &workspace {
            if case.io == "writer" {
                assert_eq!(fs::read(tree.root.join("out.txt")).unwrap(), b"prefix");
                assert_eq!(host.report().resources.opened_handles, 1);
                assert_eq!(host.report().resources.closed_handles, 1);
                if case.name == "writer-finished" {
                    assert_eq!(host.report().resources.finished_writers, 1);
                    assert_eq!(host.report().resources.aborted_writers, 0);
                } else {
                    assert_eq!(host.report().resources.finished_writers, 0);
                    assert_eq!(host.report().resources.aborted_writers, 1);
                }
                let reason = match case.name.as_str() {
                    "writer-finished" | "writer-returned-error" => "return",
                    "writer-propagated-error" => "propagate",
                    _ => "trap",
                };
                assert_eq!(close_reasons(&observed), [reason]);
            } else {
                let count = if expected_override.is_some() { 1 } else { 2 };
                assert_eq!(host.report().resources.opened_handles, count);
                assert_eq!(host.report().resources.closed_handles, count);
                assert_eq!(close_reasons(&observed), vec!["return"; count as usize]);
            }
        }
        if let Some(first) = &baseline {
            assert_eq!(first, &observed, "{} {engine}", case.name);
        } else {
            baseline = Some(observed);
        }
    }
    baseline.unwrap()
}

#[test]
fn flat_and_nonempty_nominal_values_match_independent_arithmetic_oracles() {
    for case in cases().into_iter().filter(|case| {
        matches!(
            case.name.as_str(),
            "flat-copy" | "record-loop" | "enum-loop" | "result-loop"
        )
    }) {
        let expected = match case.name.as_str() {
            "flat-copy" => vec![
                "32768".into(),
                "0".into(),
                (32768 - 1).to_string(),
                "-1".into(),
            ],
            "record-loop" => vec![(0..128).map(|n| 2 * n + 1).sum::<i32>().to_string()],
            "enum-loop" => vec![(0..128).sum::<i32>().to_string()],
            _ => vec![
                (0..128).filter(|n| n % 3 != 0).sum::<i32>().to_string(),
                (0..128).filter(|n| n % 3 == 0).count().to_string(),
            ],
        };
        assert_eq!(case.expected_output.as_ref().unwrap(), &expected);
        assert_same(&case, &source(&case), IoLimits::default(), None);
    }
}

#[test]
fn empty_records_and_empty_variants_remain_values_with_structural_equality() {
    for case in cases()
        .into_iter()
        .filter(|case| case.name.starts_with("empty-"))
    {
        assert_eq!(case.expected_output, Some(vec!["256".into()]));
        assert_same(&case, &source(&case), IoLimits::default(), None);
    }
}

#[test]
fn nested_nominal_copies_closures_and_result_moves_keep_private_snapshots() {
    for case in cases().into_iter().filter(|case| {
        matches!(
            case.name.as_str(),
            "nested-isolation" | "closure-snapshot" | "propagation-match"
        )
    }) {
        assert_same(&case, &source(&case), IoLimits::default(), None);
    }
}

#[test]
fn recursive_depth_weight_and_logical_copy_work_keep_exact_failures() {
    for case in cases()
        .into_iter()
        .filter(|case| case.error.is_some() && case.io == "none")
    {
        assert_same(&case, &source(&case), IoLimits::default(), None);
    }
}

#[test]
fn boxed_result_resource_tokens_keep_finish_abort_and_primary_error_exits() {
    for case in cases().into_iter().filter(|case| case.io != "none") {
        assert_same(&case, &source(&case), IoLimits::default(), None);
    }
}

#[test]
fn copied_and_captured_authority_keeps_shared_operation_budget() {
    let case = cases()
        .into_iter()
        .find(|case| case.name == "reader-snapshot")
        .unwrap();
    let expected = [
        "Ok{value: [\"row\\n\"]}".into(),
        "Err{error: LimitReached{}}".into(),
    ];
    assert_same(
        &case,
        &source(&case),
        IoLimits {
            operations: 2,
            ..IoLimits::default()
        },
        Some(&expected),
    );
}

#[test]
fn generated_nested_record_enum_mutations_match_independent_host_cells() {
    for seed in 0..24i32 {
        let cells = [[seed - 12, seed * 3], [20 - seed, seed * -2]];
        let row = seed as usize % 2;
        let column = seed as usize / 2 % 2;
        let changed = seed * 7 - 30;
        let text = format!(
            "record Row{{items:List<Int>}}enum Packet{{Data{{rows:List<Row>}},Empty}}\
             let original=Packet::Data(rows:[Row(items:[{},{}]),Row(items:[{},{}])]);\
             let copied=original;\
             match copied{{Packet::Data{{rows:rows}}=>{{var local=rows;local[{row}].items[{column}]={changed};\
             print(local[{row}].items[{column}]);print(rows[{row}].items[{column}]);}}Packet::Empty=>{{assert(false);}}}}\
             match original{{Packet::Data{{rows:rows}}=>{{print(rows[{row}].items[{column}]);}}Packet::Empty=>{{assert(false);}}}}\
             print(original==copied);",
            cells[0][0], cells[0][1], cells[1][0], cells[1][1]
        );
        let case = Case {
            name: format!("generated-{seed}"),
            source: "generated.origin".into(),
            expected_output: Some(vec![
                changed.to_string(),
                cells[row][column].to_string(),
                cells[row][column].to_string(),
                "true".into(),
            ]),
            error: None,
            io: "none".into(),
            measure: false,
        };
        assert_same(&case, &text, IoLimits::default(), None);
    }
}

#[test]
fn native_callback_loops_keep_record_argument_and_result_copy_isolation() {
    let text = "import \"std:list\" as list;record Row{values:List<Int>}\
        fn make(n:Int)->Row{return Row(values:[n,n+1]);}\
        let rows=list.map([1,2],fn make);\
        let kept=list.filter(rows,fn [](row:Row)->Bool{var local=row;local.values[0]=99;return true;});\
        let total=list.fold(kept,0,fn [](sum:Int,row:Row)->Int{return sum+row.values[0];});\
        print(rows);print(kept);print(total);";
    let case = Case {
        name: "native-callbacks".into(),
        source: "callbacks.origin".into(),
        expected_output: Some(vec![
            "[{values: [1, 2]}, {values: [2, 3]}]".into(),
            "[{values: [1, 2]}, {values: [2, 3]}]".into(),
            "3".into(),
        ]),
        error: None,
        io: "none".into(),
        measure: false,
    };
    assert_same(&case, text, IoLimits::default(), None);
}
