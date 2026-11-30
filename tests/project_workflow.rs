use serde_json::Value;
use std::{
    fs,
    path::PathBuf,
    process::{Command, Output},
    sync::atomic::{AtomicUsize, Ordering},
};

struct Workspace(PathBuf);

impl Workspace {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "origin-workflow-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed),
        ));
        fs::create_dir(&root).unwrap();
        Self(root)
    }

    fn cli(&self, args: &[&str]) -> Output {
        Command::new(env!("CARGO_BIN_EXE_origin"))
            .current_dir(&self.0)
            .args(args)
            .output()
            .unwrap()
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn success(output: Output) -> Vec<u8> {
    assert!(output.status.success(), "{output:?}");
    assert!(output.stderr.is_empty(), "{output:?}");
    output.stdout
}

#[test]
fn starter_runs_and_tests_without_overwriting_an_existing_directory() {
    let workspace = Workspace::new();
    success(workspace.cli(&["init", "my checkout"]));
    let root = workspace.0.join("my checkout");
    assert_eq!(fs::read_dir(&root).unwrap().count(), 4);
    let main = root.join("main.origin");
    let original = fs::read(&main).unwrap();
    assert_eq!(
        workspace.cli(&["init", "my checkout"]).status.code(),
        Some(1)
    );
    assert_eq!(fs::read(main).unwrap(), original);
    success(workspace.cli(&["project-check", "my checkout/main.origin"]));
    let output = success(workspace.cli(&["project-run", "my checkout/main.origin", "--json"]));
    let run: Value = serde_json::from_slice(&output).unwrap();
    assert_eq!(
        run["output"],
        serde_json::json!([
            "Unit price in cents:",
            "250",
            "Total for four items in cents:",
            "1000"
        ]),
    );
    for engine in ["--ir-vm", "--ir-reference"] {
        let output = success(workspace.cli(&["test", "my checkout", engine, "--json"]));
        let tests: Value = serde_json::from_slice(&output).unwrap();
        assert_eq!(tests["summary"]["passed"], 1);
    }
}

#[test]
fn rename_plan_resolves_the_selected_binding_and_checks_the_reviewed_disk_base() {
    let workspace = Workspace::new();
    success(workspace.cli(&["init", "checkout"]));
    let root = workspace.0.join("checkout");
    let main = root.join("main.origin");
    let pricing = root.join("pricing.origin");
    let test = root.join("pricing.test.origin");
    let source = concat!(
        "import \"pricing.origin\" as pricing;\r\n",
        "fn unit_price_cents() -> Int {return 7;}\r\n",
        "print(\"৳🧪\"); print(pricing.unit_price_cents());\r\n",
        "// unit_price_cents\r\n",
        "print(unit_price_cents());\r\n",
    );
    fs::write(&main, source).unwrap();
    let original_pricing = fs::read_to_string(&pricing).unwrap();
    let original_test = fs::read(&test).unwrap();
    let before = success(workspace.cli(&["project-run", "checkout/main.origin"]));
    let column = ("print(\"৳🧪\"); print(pricing.".chars().count() + 1).to_string();
    let plan_args = [
        "project-rename-plan",
        "checkout/main.origin",
        "main.origin",
        "3",
        &column,
        "item_price_cents",
        "--json",
    ];
    let mut bad_position = plan_args;
    bad_position[4] = "999";
    let error = workspace.cli(&bad_position);
    assert_eq!(error.status.code(), Some(1));
    let error: Value = serde_json::from_slice(&error.stdout).unwrap();
    assert_eq!(error["diagnostics"][0]["code"], "E0408");
    let mut conflicting_name = plan_args;
    conflicting_name[5] = "total_cents";
    assert_eq!(workspace.cli(&conflicting_name).status.code(), Some(1));

    let plan = success(workspace.cli(&plan_args));
    let parsed: Value = serde_json::from_slice(&plan).unwrap();
    assert_eq!(parsed["schema_version"], "origin.project-apply/0.1");
    assert_eq!(parsed["expected_sources"]["main.origin"], source);
    assert_eq!(
        parsed["reviewed_sources"]["main.origin"],
        source.replace("pricing.unit_price_cents()", "pricing.item_price_cents()"),
    );
    assert_eq!(fs::read_to_string(&main).unwrap(), source);
    assert!(!root.join(".origin-edit.lock").exists());
    fs::write(workspace.0.join("rename.json"), plan).unwrap();

    let apply = ["project-apply", "checkout", "rename.json", "--json"];
    let updated_pricing = format!("{original_pricing}\n// edited after review\n");
    fs::write(&pricing, &updated_pricing).unwrap();
    let stale = workspace.cli(&apply);
    assert_eq!(stale.status.code(), Some(1));
    let stale: Value = serde_json::from_slice(&stale.stdout).unwrap();
    assert_eq!(stale["diagnostics"][0]["code"], "E0822");
    assert_eq!(fs::read_to_string(&main).unwrap(), source);
    assert_eq!(fs::read_to_string(&pricing).unwrap(), updated_pricing);

    fs::write(&pricing, original_pricing).unwrap();
    let applied: Value = serde_json::from_slice(&success(workspace.cli(&apply))).unwrap();
    assert_eq!(
        applied["changed_files"],
        serde_json::json!(["main.origin", "pricing.origin"])
    );
    assert_eq!(fs::read(&test).unwrap(), original_test);
    assert_eq!(
        success(workspace.cli(&["project-run", "checkout/main.origin"])),
        before
    );
    success(workspace.cli(&["test", "checkout"]));
}
