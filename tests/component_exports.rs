//! Compiler-authoritative descriptors: no deserialized manifest is callable.
use origin_lang::{
    component::{Limits, ManifestType, Role},
    project::{self, ProjectCompilation},
};
use std::collections::BTreeMap;

const SOURCE: &str = r#"import "std:result" as result;
record Props { title: Text }
record State { count: Int }
enum Event { Add { delta: Int }, Reset }
record View { text: Text }
enum UiError { Invalid { message: Text } }
fn init(props: Props) -> result.Result<State, UiError> {
    return result.Result::Ok(value: State(count: 0));
}
fn update(props: Props, state: State, event: Event) -> result.Result<State, UiError> {
    return result.Result::Ok(value: state);
}
fn view(props: Props, state: State) -> result.Result<View, UiError> {
    return result.Result::Ok(value: View(text: props.title));
}
"#;
fn compile(source: &str) -> ProjectCompilation {
    project::compile_project(
        "main.origin",
        &BTreeMap::from([("main.origin".into(), source.into())]),
    )
    .unwrap_or_else(|e| panic!("fixture must pass source checking: {e:?}\n{source}"))
}
fn reject(source: &str, message: &str) {
    let error = compile(source).component_exports().unwrap_err();
    assert_eq!(error.diagnostic.code, "E0810");
    assert!(error.diagnostic.message.contains(message), "{error:?}");
    assert!(!error.path.is_empty());
}
fn no_numbers(value: &serde_json::Value) {
    match value {
        serde_json::Value::Number(_) => panic!("manifest contains a JSON integer"),
        serde_json::Value::Array(items) => items.iter().for_each(no_numbers),
        serde_json::Value::Object(fields) => fields.values().for_each(no_numbers),
        _ => {}
    }
}

#[test]
fn exact_role_models_source_identities_and_canonical_manifest_are_preserved() {
    let project = compile(SOURCE);
    let checked = project.component_exports().unwrap();
    let manifest = checked.manifest();
    assert_eq!(manifest.schema_version, "origin.component-manifest/0.1");
    assert_eq!(manifest.entry, "main.origin");
    assert_eq!(
        manifest.exports.iter().map(|e| e.role).collect::<Vec<_>>(),
        Role::ALL
    );
    assert_eq!(
        manifest
            .exports
            .iter()
            .map(|e| e.parameters.len())
            .collect::<Vec<_>>(),
        [1, 3, 2]
    );
    for export in &manifest.exports {
        let start: usize = export.span.start.parse().unwrap();
        let end: usize = export.span.end.parse().unwrap();
        assert_eq!(&SOURCE[start..end], export.role.as_str());
        assert!(export.transitive_effects.is_empty());
        assert_eq!(export.path, "main.origin");
    }
    let wire = serde_json::to_value(manifest).unwrap();
    no_numbers(&wire);
    assert_eq!(
        wire,
        serde_json::to_value(project.component_exports().unwrap().manifest()).unwrap()
    );
    assert_eq!(manifest.limits.value_depth, "64");
    assert_eq!(manifest.limits.value_nodes, "262144");
}

#[test]
fn descriptor_emission_shares_every_operation_body_and_preserves_old_entry_modes() {
    let project = compile(SOURCE);
    let ir = project.lower_ir().unwrap();
    let old = ir.emit_native().unwrap();
    let old_wasm = ir.emit_wasm().unwrap();
    let checked = project.component_exports().unwrap();
    let native = checked.emit_native().unwrap();
    let wasm = checked.emit_wasm().unwrap();
    let old_body = old
        .rust_source
        .split_once("fn main(){std::process::exit(driver(&PROGRAM));}\n")
        .unwrap()
        .1;
    assert!(native.rust_source.ends_with(old_body));
    assert!(wasm.rust_source.ends_with(old_body));
    assert!(native.rust_source.contains("component::driver(&BUNDLE)"));
    assert!(wasm.rust_source.contains("static BUNDLE:"));
    assert_eq!(
        wasm.rust_source
            .lines()
            .filter(|l| l.starts_with("#[unsafe(no_mangle)]"))
            .count(),
        6
    );
    assert!(wasm.rust_source.contains("origin_component_request_begin"));
    assert!(!wasm.rust_source.contains("origin_wasm_request_begin"));
    assert!(!wasm.rust_source.contains("serde_json::from"));
    assert!(!old_wasm.rust_source.contains("component_data"));
    assert!(!old.rust_source.contains("BUNDLE"));
    assert_eq!(native.target, "native");
    assert_eq!(wasm.target, "wasm32-unknown-unknown");
    assert_eq!(wasm.host_abi, "origin.component-host/1");
    assert_eq!(wasm.runtime_abi, "origin.native-runtime/2");
    assert!(!wasm.test_hooks);
}

#[test]
fn concrete_generic_field_substitution_uses_actual_argument_types() {
    let source = SOURCE
        .replace(
            "record State { count: Int }",
            "record Box<T> { value: T }\nrecord State { count: Box<Int> }",
        )
        .replace("State(count: 0)", "State(count: Box(value: 0))");
    let checked = compile(&source).component_exports().unwrap();
    let manifest = checked.manifest();
    let ManifestType::Record { fields, .. } =
        &manifest.types[manifest.models.state.parse::<usize>().unwrap()]
    else {
        panic!("State")
    };
    let ManifestType::Record {
        arguments, fields, ..
    } = &manifest.types[fields[0].type_id.parse::<usize>().unwrap()]
    else {
        panic!("Box<Int>")
    };
    assert_eq!(arguments.len(), 1);
    assert_eq!(fields[0].type_id, arguments[0]);
    assert!(matches!(
        manifest.types[fields[0].type_id.parse::<usize>().unwrap()],
        ManifestType::Int { .. }
    ));
}

#[test]
fn recursive_nominal_data_produces_a_finite_cyclic_descriptor() {
    let source = SOURCE
        .replace(
            "record State { count: Int }",
            "record Node { children: List<Node> }\nrecord State { count: Node }",
        )
        .replace("State(count: 0)", "State(count: Node(children: []))");
    let checked = compile(&source).component_exports().unwrap();
    let types = &checked.manifest().types;
    let (node_id, children) = types
        .iter()
        .enumerate()
        .find_map(|(i, t)| match t {
            ManifestType::Record {
                runtime_name,
                fields,
                ..
            } if runtime_name.ends_with("#Node") => {
                Some((i, fields[0].type_id.parse::<usize>().unwrap()))
            }
            _ => None,
        })
        .unwrap();
    let ManifestType::List { element, .. } = &types[children] else {
        panic!("children")
    };
    assert_eq!(element, node_id.to_string().as_str());
    assert!(types.len() < 32);
}

#[test]
fn hidden_function_fields_and_phantom_arguments_are_not_data_exports() {
    reject(
        &SOURCE.replace(
            "record Props { title: Text }",
            "record Phantom<T> {}\nrecord Props { title: Text, hidden: Phantom<Fn(Int)->Int> }",
        ),
        "Fn values",
    );
    reject(
        &SOURCE.replace(
            "enum UiError { Invalid { message: Text } }",
            "enum UiError { Invalid { message: Text }, Hidden { callback: Fn(Int)->Int } }",
        ),
        "Fn values",
    );
}

#[test]
fn opaque_authority_and_resource_parameters_cannot_cross_the_boundary() {
    reject(
        &SOURCE.replace(
            "record Props { title: Text }",
            "opaque Token;\nrecord Props { title: Text, hidden: Token }",
        ),
        "opaque authority or resources",
    );
    let source = format!(
        "import \"std:fs\" as fs;\n{}",
        SOURCE.replace(
            "enum Event { Add { delta: Int }, Reset }",
            "enum Event { Add { delta: Int }, Reset, Hidden { token: fs.ReadDir } }"
        )
    );
    reject(&source, "opaque authority or resources");
    let source = format!(
        "import \"std:fs\" as fs;\n{}",
        SOURCE.replace(
            "fn view(props: Props, state: State)",
            "fn view(props: Props, state: State, file: fs.ReadFile)"
        )
    );
    reject(&source, "opaque authority or resources");
}

#[test]
fn canonical_result_identity_cannot_be_forged_by_an_equivalent_local_enum() {
    let source = format!(
        "enum Result<T,E> {{ Ok {{ value:T }}, Err {{ error:E }} }}\n{}",
        SOURCE.replace("result.Result", "Result")
    );
    reject(&source, "canonical std:result.Result");
}

#[test]
fn role_arity_generic_exports_and_model_identity_mismatches_reject() {
    reject(
        &SOURCE.replace("fn init(props: Props)", "fn init()"),
        "requires 1 parameters",
    );
    reject(
        &SOURCE.replace("fn init(props: Props)", "fn init<T>(props: Props)"),
        "monomorphic ordinary",
    );
    let source = SOURCE.replace("record State { count: Int }", "record State { count: Int }\nrecord OtherState { count: Int }")
        .replace("fn update(props: Props, state: State, event: Event) -> result.Result<State, UiError>","fn update(props: Props, state: OtherState, event: Event) -> result.Result<OtherState, UiError>");
    reject(&source, "model identities");
}

#[test]
fn reachable_host_effects_reject_but_unused_helpers_and_local_mutation_remain() {
    reject(
        &SOURCE.replace(
            "return result.Result::Ok(value: View(text: props.title));",
            "print(props.title); return result.Result::Ok(value: View(text: props.title));",
        ),
        "unsupported host effects",
    );
    let transitive = format!(
        "fn noisy()->Text {{ print(\"hidden\"); return \"x\"; }}\n{}",
        SOURCE.replace("View(text: props.title)", "View(text: noisy())")
    );
    reject(&transitive, "unsupported host effects");
    let allowed = format!(
        "fn unused()->Unit {{ print(\"unused\"); }}\n{}",
        SOURCE.replace(
            "return result.Result::Ok(value: state);",
            "var local=state; local.count=local.count+1; return result.Result::Ok(value: local);"
        )
    );
    assert!(compile(&allowed).component_exports().is_ok());
}

#[test]
fn entry_script_is_rejected_instead_of_running_or_silently_ignoring_it() {
    reject(
        &format!("{SOURCE}\nprint(\"must not run\");"),
        "declarations only",
    );
}

#[test]
fn descriptor_and_generated_source_budgets_are_checked() {
    let project = compile(SOURCE);
    for limits in [
        Limits {
            descriptor_nodes: 0,
            ..Limits::default()
        },
        Limits {
            descriptor_work: 0,
            ..Limits::default()
        },
        Limits {
            descriptor_nodes: 4097,
            ..Limits::default()
        },
    ] {
        assert_eq!(
            project
                .component_exports_with_limits(limits)
                .unwrap_err()
                .diagnostic
                .code,
            "E0810"
        );
    }
    let checked = project
        .component_exports_with_limits(Limits {
            source_bytes: 0,
            ..Limits::default()
        })
        .unwrap();
    assert_eq!(checked.emit_wasm().unwrap_err().diagnostic.code, "E0801");
    let bytes = project
        .component_exports()
        .unwrap()
        .emit_wasm()
        .unwrap()
        .rust_source
        .len();
    assert!(
        project
            .component_exports_with_limits(Limits {
                source_bytes: bytes,
                ..Limits::default()
            })
            .unwrap()
            .emit_wasm()
            .is_ok()
    );
    assert!(
        project
            .component_exports_with_limits(Limits {
                source_bytes: bytes - 1,
                ..Limits::default()
            })
            .unwrap()
            .emit_wasm()
            .is_err()
    );
}
