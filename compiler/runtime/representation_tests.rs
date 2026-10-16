use super::*;

const SITE: Span = Span { start: 3, end: 8 };

fn trap<T>(result: Result<T, Signal>) -> Diagnostic {
    match result {
        Err(Signal::Trap(diagnostic)) => diagnostic,
        _ => panic!("expected a runtime trap"),
    }
}

fn nested_list(depth: usize) -> Value {
    let mut value = Value::Int(1);
    for _ in 0..depth {
        let weight = 32 + value.weight();
        value = Value::List {
            elements: vec![value],
            weight,
        };
    }
    value
}

#[test]
fn constructors_preserve_work_and_depth_failure_precedence() {
    let mut host = crate::host_io::IoHost::default();
    let mut core = Core::new(&mut host);
    let child = nested_list(VALUE_DEPTH_LIMIT);
    assert_eq!(child.depth(), VALUE_DEPTH_LIMIT);
    let record_weight = 32 + "Record".len() + "item".len() + child.weight();
    let enum_weight = 32 + "Enum".len() + "Some".len() + "item".len() + child.weight();

    // Nominal constructors charge first; list/value admission checks depth
    // first. These orders must not change during a backing representation edit.
    core.work = 0;
    let diagnostic = trap(core.record("Record", vec![("item", child.clone())], SITE));
    assert_eq!((diagnostic.code.as_str(), diagnostic.span), ("E0313", SITE));
    assert_eq!(core.work, 0);
    let diagnostic = trap(core.enum_value("Enum", "Some", vec![("item", child.clone())], SITE));
    assert_eq!((diagnostic.code.as_str(), diagnostic.span), ("E0313", SITE));
    assert_eq!(core.work, 0);
    let diagnostic = trap(core.list(vec![child.clone()], SITE));
    assert_eq!((diagnostic.code.as_str(), diagnostic.span), ("E0317", SITE));
    assert_eq!(core.work, 0);

    core.work = WORK_LIMIT;
    assert_eq!(
        trap(core.record("Record", vec![("item", child.clone())], SITE)).code,
        "E0317"
    );
    assert_eq!(core.work, WORK_LIMIT - record_weight);
    core.work = WORK_LIMIT;
    assert_eq!(
        trap(core.enum_value("Enum", "Some", vec![("item", child.clone())], SITE)).code,
        "E0317"
    );
    assert_eq!(core.work, WORK_LIMIT - enum_weight);
    core.work = WORK_LIMIT;
    assert_eq!(trap(core.list(vec![child], SITE)).code, "E0317");
    assert_eq!(core.work, WORK_LIMIT);
}

#[test]
fn deep_nominal_copies_remain_independent_with_exact_logical_charges() {
    let mut host = crate::host_io::IoHost::default();
    let mut core = Core::new(&mut host);
    let list = core.list(vec![Value::Text("old".into())], SITE).unwrap();
    let variant = core
        .enum_value("Envelope", "Has", vec![("value", list)], SITE)
        .unwrap();
    let original = core
        .record("Root", vec![("payload", variant)], SITE)
        .unwrap();
    let weight = original.weight();
    assert_eq!(original.depth(), 3);
    core.work = weight - 1;
    let diagnostic = trap(core.copy(&original, SITE));
    assert_eq!((diagnostic.code.as_str(), diagnostic.span), ("E0313", SITE));
    assert_eq!(core.work, weight - 1);
    core.work = weight;
    let mut copied = core.copy(&original, SITE).unwrap();
    assert_eq!(core.work, 0);
    assert_eq!(copied, original);
    let Value::Record(record) = &mut copied else {
        unreachable!()
    };
    let Value::Enum(variant) = record.fields.get_mut("payload").unwrap() else {
        unreachable!()
    };
    let Value::List { elements, .. } = variant.fields.get_mut("value").unwrap() else {
        unreachable!()
    };
    elements[0] = Value::Text("new".into());
    assert_ne!(copied, original);
    assert_eq!(copied.weight(), weight);
    assert_eq!(copied.depth(), original.depth());
    let mut old_text = String::new();
    let mut new_text = String::new();
    display(&original, false, &mut old_text);
    display(&copied, false, &mut new_text);
    assert_eq!(old_text, "{payload: Has{value: [\"old\"]}}");
    assert_eq!(new_text, "{payload: Has{value: [\"new\"]}}");
    assert_eq!(display_size(&original, false), Some(old_text.len()));
    assert_eq!(display_size(&copied, false), Some(new_text.len()));
}

#[test]
fn alternating_owned_aggregates_keep_the_inclusive_depth_boundary() {
    let mut host = crate::host_io::IoHost::default();
    let mut core = Core::new(&mut host);
    let mut value = Value::Int(1);
    let mut expected_weight = 32;
    for level in 0..VALUE_DEPTH_LIMIT {
        value = match level % 3 {
            0 => {
                expected_weight += 32 + "R".len() + "next".len();
                core.record("R", vec![("next", value)], SITE).unwrap()
            }
            1 => {
                expected_weight += 32 + "E".len() + "Link".len() + "next".len();
                core.enum_value("E", "Link", vec![("next", value)], SITE)
                    .unwrap()
            }
            _ => {
                expected_weight += 32;
                core.list(vec![value], SITE).unwrap()
            }
        };
        assert_eq!(value.depth(), level + 1);
        assert_eq!(value.weight(), expected_weight);
    }
    core.validate_value(&value, SITE).unwrap();
    let copied = core.copy(&value, SITE).unwrap();
    assert_eq!(copied, value);
    let diagnostic = trap(core.enum_value("E", "Link", vec![("next", copied)], SITE));
    assert_eq!((diagnostic.code.as_str(), diagnostic.span), ("E0317", SITE));
}

#[test]
fn private_layout_observation_matches_native_wrapper() {
    use std::mem::{align_of, size_of};
    assert_eq!(size_of::<Value>(), size_of::<native::Val>());
    assert_eq!(align_of::<Value>(), align_of::<native::Val>());
    assert_eq!(size_of::<Option<Value>>(), size_of::<Option<native::Val>>());
    // Observations belong to this exact target/toolchain build; no byte count
    // is part of ORIGIN source semantics, the semantic wire or a public ABI.
    println!(
        "{}",
        serde_json::json!({
            "report_version": "origin.private-runtime-layout/1",
            "target_arch": std::env::consts::ARCH,
            "target_os": std::env::consts::OS,
            "pointer_bytes": size_of::<usize>(),
            "value_bytes": size_of::<Value>(),
            "value_alignment": align_of::<Value>(),
            "option_value_bytes": size_of::<Option<Value>>(),
            "native_value_bytes": size_of::<native::Val>(),
            "native_value_alignment": align_of::<native::Val>(),
            "option_native_value_bytes": size_of::<Option<native::Val>>(),
            "record_payload_bytes": size_of::<RecordValue>(),
            "enum_payload_bytes": size_of::<EnumValue>(),
        })
    );
}
