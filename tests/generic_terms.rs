#[path = "../experiments/generics/type_terms.rs"]
mod model;

use model::{
    DeclarationKind as Kind, Error, Header, Limits, Node, Scalar, Term, Unifier, Universe,
    function, list, nominal, parameter, scalar,
};
use std::sync::Arc;

fn universe() -> Universe {
    Universe::new([
        Header {
            id: "main.origin#Result".into(),
            kind: Kind::Enum,
            parameters: 2,
        },
        Header {
            id: "other.origin#Result".into(),
            kind: Kind::Enum,
            parameters: 2,
        },
        Header {
            id: "main.origin#Pair".into(),
            kind: Kind::Record,
            parameters: 2,
        },
        Header {
            id: "main.origin#Error".into(),
            kind: Kind::Enum,
            parameters: 0,
        },
        Header {
            id: "main.origin#identity".into(),
            kind: Kind::Function,
            parameters: 1,
        },
        Header {
            id: "other.origin#identity".into(),
            kind: Kind::Function,
            parameters: 1,
        },
    ])
    .unwrap()
}
fn solver(universe: &Universe) -> Unifier<'_> {
    Unifier::new(universe, Limits::default()).unwrap()
}
fn result(a: Term, b: Term) -> Term {
    nominal("main.origin#Result", vec![a, b])
}

#[test]
fn function_terms_unify_inputs_and_results_transactionally() {
    let universe = universe();
    let mut u = solver(&universe);
    let variable = u.fresh().unwrap();
    let callable = function(vec![variable.clone()], variable.clone());
    u.unify(&[(
        callable.clone(),
        function(vec![scalar(Scalar::Int)], scalar(Scalar::Text)),
    )])
    .unwrap_err();
    u.unify(&[(
        callable,
        function(vec![scalar(Scalar::Bool)], scalar(Scalar::Bool)),
    )])
    .unwrap();
    assert_eq!(u.normalize(&variable).unwrap(), scalar(Scalar::Bool));
}
#[test]
fn function_terms_reject_recursive_variables_and_mismatched_arity() {
    let universe = universe();
    let mut u = solver(&universe);
    let variable = u.fresh().unwrap();
    assert_eq!(
        u.unify(&[(
            variable.clone(),
            function(vec![variable], scalar(Scalar::Int))
        )]),
        Err(Error::OccursCheck)
    );
    assert_eq!(
        u.unify(&[(
            function(vec![], scalar(Scalar::Int)),
            function(vec![scalar(Scalar::Int)], scalar(Scalar::Int))
        )]),
        Err(Error::Mismatch)
    );
}
#[test]
fn generic_instantiation_rewrites_nested_function_types() {
    let universe = universe();
    let mut u = solver(&universe);
    let parameter = parameter("main.origin#identity", 0);
    let template = function(vec![list(parameter.clone())], parameter);
    let actual = u
        .instantiate(
            "main.origin#identity",
            &[template],
            Some(&[scalar(Scalar::Text)]),
        )
        .unwrap();
    assert_eq!(
        actual,
        [function(
            vec![list(scalar(Scalar::Text))],
            scalar(Scalar::Text)
        )]
    );
}

#[test]
fn contextual_result_inference_solves_both_parameters_and_preserves_nominal_identity() {
    let universe = universe();
    let mut u = solver(&universe);
    let templates = [
        result(
            parameter("main.origin#Result", 0),
            parameter("main.origin#Result", 1),
        ),
        parameter("main.origin#Result", 0),
    ];
    let instance = u
        .instantiate("main.origin#Result", &templates, None)
        .unwrap();
    u.unify(&[
        (instance[1].clone(), scalar(Scalar::Int)),
        (
            instance[0].clone(),
            result(scalar(Scalar::Int), scalar(Scalar::Text)),
        ),
    ])
    .unwrap();
    assert_eq!(
        u.ground(&instance[0]).unwrap(),
        result(scalar(Scalar::Int), scalar(Scalar::Text))
    );
    assert_eq!(u.ground(&instance[1]).unwrap(), scalar(Scalar::Int));
}

#[test]
fn uninferred_error_parameter_is_ambiguous_until_context_supplies_it() {
    let universe = universe();
    let mut u = solver(&universe);
    let instance = u
        .instantiate(
            "main.origin#Result",
            &[
                result(
                    parameter("main.origin#Result", 0),
                    parameter("main.origin#Result", 1),
                ),
                parameter("main.origin#Result", 0),
            ],
            None,
        )
        .unwrap();
    u.unify(&[(instance[1].clone(), scalar(Scalar::Int))])
        .unwrap();
    assert_eq!(u.ground(&instance[0]), Err(Error::Ambiguous));
    u.unify(&[(
        instance[0].clone(),
        result(scalar(Scalar::Int), scalar(Scalar::Text)),
    )])
    .unwrap();
    assert_eq!(
        u.ground(&instance[0]).unwrap(),
        result(scalar(Scalar::Int), scalar(Scalar::Text))
    );
}

#[test]
fn repeated_instantiations_have_independent_fresh_variables() {
    let universe = universe();
    let mut u = solver(&universe);
    let templates = [result(
        parameter("main.origin#Result", 0),
        parameter("main.origin#Result", 1),
    )];
    let first = u
        .instantiate("main.origin#Result", &templates, None)
        .unwrap();
    let second = u
        .instantiate("main.origin#Result", &templates, None)
        .unwrap();
    let a = result(scalar(Scalar::Int), scalar(Scalar::Text));
    let b = result(scalar(Scalar::Bool), scalar(Scalar::Int));
    u.unify(&[
        (first[0].clone(), a.clone()),
        (second[0].clone(), b.clone()),
    ])
    .unwrap();
    assert_eq!(u.ground(&first[0]).unwrap(), a);
    assert_eq!(u.ground(&second[0]).unwrap(), b);
}

#[test]
fn rigid_parameters_are_not_inference_variables_or_interchangeable_across_owners() {
    let universe = universe();
    let mut u = solver(&universe);
    let a = parameter("main.origin#identity", 0);
    let b = parameter("other.origin#identity", 0);
    assert_eq!(
        u.unify(&[(a.clone(), scalar(Scalar::Int))]),
        Err(Error::Mismatch)
    );
    assert_eq!(u.unify(&[(a.clone(), b)]), Err(Error::Mismatch));
    assert_eq!(u.normalize(&a).unwrap(), a);
    assert_eq!(u.ground(&a), Err(Error::RigidParameter));
    let instantiated = u.instantiate("main.origin#identity", &[a], None).unwrap();
    u.unify(&[(instantiated[0].clone(), scalar(Scalar::Int))])
        .unwrap();
    assert_eq!(u.ground(&instantiated[0]).unwrap(), scalar(Scalar::Int));
}

#[test]
fn substitution_does_not_capture_foreign_parameters_and_reuses_shared_terms() {
    let universe = universe();
    let mut u = solver(&universe);
    let own = parameter("main.origin#identity", 0);
    let foreign = parameter("other.origin#identity", 0);
    let template = nominal("main.origin#Pair", vec![own.clone(), foreign.clone()]);
    let args = [list(scalar(Scalar::Int))];
    let result = u
        .instantiate(
            "main.origin#identity",
            &[template, own.clone(), own],
            Some(&args),
        )
        .unwrap();
    assert_eq!(
        result[0],
        nominal("main.origin#Pair", vec![args[0].clone(), foreign])
    );
    assert!(Arc::ptr_eq(&result[1], &result[2]));
    assert!(Arc::ptr_eq(&result[1], &args[0]));
}

#[test]
fn nominal_instances_are_invariant_and_equal_shapes_do_not_unify() {
    let universe = universe();
    let mut u = solver(&universe);
    let a = result(scalar(Scalar::Int), scalar(Scalar::Text));
    let b = result(scalar(Scalar::Bool), scalar(Scalar::Text));
    let c = nominal(
        "other.origin#Result",
        vec![scalar(Scalar::Int), scalar(Scalar::Text)],
    );
    assert_eq!(u.unify(&[(a.clone(), b)]), Err(Error::Mismatch));
    assert_eq!(u.unify(&[(a, c)]), Err(Error::Mismatch));
    assert_eq!(u.binding_count(), 0);
}

#[test]
fn failed_multi_constraint_inference_rolls_back_all_new_bindings_but_spends_work() {
    let universe = universe();
    let mut u = solver(&universe);
    let variable = u.fresh().unwrap();
    let before = u.remaining_work();
    assert_eq!(
        u.unify(&[
            (variable.clone(), scalar(Scalar::Int)),
            (scalar(Scalar::Text), scalar(Scalar::Bool))
        ]),
        Err(Error::Mismatch)
    );
    assert_eq!(u.binding_count(), 0);
    assert!(u.remaining_work() < before);
    assert_eq!(u.ground(&variable), Err(Error::Ambiguous));
    u.unify(&[(variable.clone(), scalar(Scalar::Bool))])
        .unwrap();
    assert_eq!(u.ground(&variable).unwrap(), scalar(Scalar::Bool));
}

#[test]
fn direct_and_indirect_occurs_checks_reject_infinite_types_without_corrupting_bindings() {
    let universe = universe();
    let mut u = solver(&universe);
    let a = u.fresh().unwrap();
    let b = u.fresh().unwrap();
    assert_eq!(
        u.unify(&[(a.clone(), list(a.clone()))]),
        Err(Error::OccursCheck)
    );
    assert_eq!(u.binding_count(), 0);
    u.unify(&[(a.clone(), b.clone())]).unwrap();
    assert_eq!(
        u.unify(&[(b.clone(), result(scalar(Scalar::Int), a.clone()))]),
        Err(Error::OccursCheck)
    );
    assert_eq!(u.binding_count(), 1);
    u.unify(&[(b, scalar(Scalar::Text))]).unwrap();
    assert_eq!(u.ground(&a).unwrap(), scalar(Scalar::Text));
    let c = u.fresh().unwrap();
    let d = u.fresh().unwrap();
    let count = u.binding_count();
    assert_eq!(
        u.unify(&[(c.clone(), d.clone()), (d, list(c))]),
        Err(Error::OccursCheck)
    );
    assert_eq!(u.binding_count(), count);
}

#[test]
fn inference_variables_from_different_sessions_cannot_capture_each_other() {
    let universe = universe();
    let mut first = solver(&universe);
    let mut second = solver(&universe);
    let a = first.fresh().unwrap();
    let b = second.fresh().unwrap();
    assert_eq!(
        first.unify(&[(a.clone(), b.clone())]),
        Err(Error::ForeignVariable)
    );
    assert_eq!(second.normalize(&a), Err(Error::ForeignVariable));
    second.unify(&[(b.clone(), scalar(Scalar::Unit))]).unwrap();
    assert_eq!(second.ground(&b).unwrap(), scalar(Scalar::Unit));
}

#[test]
fn registry_arity_parameter_scope_and_template_validation_are_explicit() {
    let universe = universe();
    let mut u = solver(&universe);
    for (term, error) in [
        (nominal("missing", vec![]), Error::UnknownDeclaration),
        (
            nominal("main.origin#Result", vec![scalar(Scalar::Int)]),
            Error::Arity,
        ),
        (
            nominal("main.origin#identity", vec![scalar(Scalar::Int)]),
            Error::NotADataType,
        ),
        (parameter("main.origin#Result", 2), Error::InvalidParameter),
    ] {
        assert_eq!(u.normalize(&term), Err(error));
    }
    let variable = u.fresh().unwrap();
    u.unify(&[(variable.clone(), scalar(Scalar::Int))]).unwrap();
    assert_eq!(
        u.instantiate("main.origin#identity", &[variable], None),
        Err(Error::TemplateVariable)
    );
    assert_eq!(
        u.instantiate("main.origin#Result", &[], Some(&[scalar(Scalar::Int)])),
        Err(Error::Arity)
    );
    assert!(matches!(
        Universe::new([
            Header {
                id: "x".into(),
                kind: Kind::Record,
                parameters: 0
            },
            Header {
                id: "x".into(),
                kind: Kind::Enum,
                parameters: 0
            }
        ]),
        Err(Error::DuplicateHeader)
    ));
    assert!(matches!(
        Universe::new([Header {
            id: "".into(),
            kind: Kind::Record,
            parameters: 0
        }]),
        Err(Error::InvalidHeader)
    ));
    assert!(matches!(
        Universe::new([Header {
            id: "x".into(),
            kind: Kind::Record,
            parameters: 33
        }]),
        Err(Error::InvalidHeader)
    ));
}

#[test]
fn long_alias_chains_are_normalized_with_bounded_work_and_no_recursive_alias_walk() {
    let universe = universe();
    let mut u = solver(&universe);
    let variables: Vec<_> = (0..900).map(|_| u.fresh().unwrap()).collect();
    let mut pairs: Vec<_> = variables
        .windows(2)
        .map(|p| (p[0].clone(), p[1].clone()))
        .collect();
    pairs.push((variables.last().unwrap().clone(), scalar(Scalar::Int)));
    u.unify(&pairs).unwrap();
    assert_eq!(u.ground(&variables[0]).unwrap(), scalar(Scalar::Int));
    assert!(u.remaining_work() > 10_000);
}

#[test]
fn depth_and_cumulative_work_limits_reject_growth_without_partial_commit() {
    let universe = universe();
    let mut u = solver(&universe);
    let mut deep = scalar(Scalar::Int);
    for _ in 0..33 {
        deep = list(deep);
    }
    assert_eq!(u.normalize(&deep), Err(Error::DepthLimit));
    let mut limited = Unifier::new(&universe, Limits { depth: 32, work: 8 }).unwrap();
    let variable = limited.fresh().unwrap();
    assert_eq!(
        limited.unify(&[(variable, scalar(Scalar::Int))]),
        Err(Error::WorkLimit)
    );
    assert_eq!(limited.binding_count(), 0);
    assert_eq!(limited.remaining_work(), 0);
    assert!(matches!(
        Unifier::new(
            &universe,
            Limits {
                depth: 129,
                work: 10
            }
        ),
        Err(Error::InvalidLimits)
    ));
    assert!(matches!(
        Unifier::new(&universe, Limits { depth: 32, work: 0 }),
        Err(Error::InvalidLimits)
    ));
}

#[test]
fn shared_substitution_checks_expanded_depth_even_when_nodes_are_memoized() {
    let universe = universe();
    let mut u = solver(&universe);
    let own = parameter("main.origin#identity", 0);
    let mut template = own.clone();
    for _ in 0..31 {
        template = list(template);
    }
    let mut argument = scalar(Scalar::Int);
    for _ in 0..2 {
        argument = list(argument);
    }
    assert_eq!(
        u.instantiate("main.origin#identity", &[own, template], Some(&[argument])),
        Err(Error::DepthLimit)
    );
}

#[test]
fn recursive_declaration_references_remain_finite_without_expanding_fields() {
    let universe = Universe::new([Header {
        id: "Tree".into(),
        kind: Kind::Enum,
        parameters: 1,
    }])
    .unwrap();
    let mut u = solver(&universe);
    // A future Tree<T> payload may contain List<Tree<T>>; the type term is finite.
    let template = list(nominal("Tree", vec![parameter("Tree", 0)]));
    let specialized = u
        .instantiate("Tree", &[template], Some(&[scalar(Scalar::Int)]))
        .unwrap();
    assert_eq!(
        u.ground(&specialized[0]).unwrap(),
        list(nominal("Tree", vec![scalar(Scalar::Int)]))
    );
}

#[test]
fn generated_ground_instances_match_independent_nested_type_oracle() {
    let universe = universe();
    for depth in 0..20 {
        for scalar_type in [Scalar::Int, Scalar::Bool, Scalar::Text, Scalar::Unit] {
            let mut u = solver(&universe);
            let template = result(
                parameter("main.origin#Result", 0),
                list(parameter("main.origin#Result", 1)),
            );
            let instance = u
                .instantiate("main.origin#Result", &[template], None)
                .unwrap();
            let mut value = scalar(scalar_type);
            for _ in 0..depth {
                value = list(value);
            }
            let expected = result(value.clone(), list(nominal("main.origin#Error", vec![])));
            u.unify(&[(instance[0].clone(), expected.clone())]).unwrap();
            assert_eq!(u.ground(&instance[0]).unwrap(), expected);
        }
    }
}

#[test]
fn concrete_specialization_is_accepted_by_the_real_origin_pipeline() {
    let universe = universe();
    for value in -32..32 {
        let mut u = solver(&universe);
        let templates = [
            parameter("main.origin#Result", 0),
            parameter("main.origin#Result", 1),
        ];
        let fields = u
            .instantiate(
                "main.origin#Result",
                &templates,
                Some(&[list(scalar(Scalar::Int)), scalar(Scalar::Text)]),
            )
            .unwrap();
        let type_text = |term: &Term| match term.as_ref() {
            Node::List(element) if matches!(element.as_ref(), Node::Scalar(Scalar::Int)) => {
                "List<Int>"
            }
            Node::Scalar(Scalar::Text) => "Text",
            _ => panic!("unexpected ground specialization"),
        };
        let left = u.ground(&fields[0]).unwrap();
        let right = u.ground(&fields[1]).unwrap();
        let source = format!(
            "enum SpecializedResult{{Ok{{value:{}}},Err{{error:{}}}}} let result=SpecializedResult::Ok(value:[{value},{}]); match result{{SpecializedResult::Ok{{value:n}}=>{{print(n[0]+n[1]);}} SpecializedResult::Err{{error:e}}=>{{print(e);}}}}",
            type_text(&left),
            type_text(&right),
            -value
        );
        let compilation = origin_lang::compile(&source).unwrap();
        assert_eq!(compilation.run().unwrap(), ["0"]);
        assert_eq!(
            compilation.effects().nodes[0].transitive,
            [origin_lang::effects::Effect::BufferedOutput]
        );
    }
}

#[test]
fn generated_constraints_match_independent_finite_assignment_search() {
    // In this corpus, each equation has at most one List on either side and
    // there are three variables. Any finite solution needs a representative
    // with at most four Lists: a three-variable chain plus a ground List.
    let universe = Universe::default();
    let mut seed = 7919u32;
    let mut accepted = 0;
    let mut rejected = 0;
    for case in 0..256 {
        let mut u = solver(&universe);
        let variables: Vec<_> = (0..3).map(|_| u.fresh().unwrap()).collect();
        let terms: Vec<_> = variables
            .iter()
            .cloned()
            .chain(variables.iter().cloned().map(list))
            .chain([
                scalar(Scalar::Int),
                scalar(Scalar::Bool),
                list(scalar(Scalar::Int)),
                list(scalar(Scalar::Bool)),
            ])
            .collect();
        let mut equations = Vec::new();
        for _ in 0..(1 + case % 6) {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let a = ((seed >> 12) % 10) as usize;
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            let b = ((seed >> 12) % 10) as usize;
            equations.push((a, b));
        }
        let evaluate = |index: usize, values: &[(u8, usize); 3]| match index {
            0..=2 => values[index],
            3..=5 => (values[index - 3].0, values[index - 3].1 + 1),
            6 => (0, 0),
            7 => (1, 0),
            8 => (0, 1),
            9 => (1, 1),
            _ => unreachable!(),
        };
        let mut witness = None;
        'search: for a in 0..10 {
            for b in 0..10 {
                for c in 0..10 {
                    let values = [a, b, c].map(|n| ((n % 2) as u8, n / 2));
                    if equations
                        .iter()
                        .all(|(a, b)| evaluate(*a, &values) == evaluate(*b, &values))
                    {
                        witness = Some(values);
                        break 'search;
                    }
                }
            }
        }
        let pairs: Vec<_> = equations
            .iter()
            .map(|(a, b)| (terms[*a].clone(), terms[*b].clone()))
            .collect();
        let inferred = u.unify(&pairs);
        assert_eq!(
            inferred.is_ok(),
            witness.is_some(),
            "case {case}: {equations:?}"
        );
        if let Some(values) = witness {
            accepted += 1;
            let expected: Vec<_> = values
                .into_iter()
                .map(|(base, depth)| {
                    let mut term = scalar(if base == 0 { Scalar::Int } else { Scalar::Bool });
                    for _ in 0..depth {
                        term = list(term);
                    }
                    term
                })
                .collect();
            u.unify(
                &variables
                    .iter()
                    .cloned()
                    .zip(expected.iter().cloned())
                    .collect::<Vec<_>>(),
            )
            .unwrap();
            for (variable, expected) in variables.iter().zip(expected) {
                assert_eq!(u.ground(variable).unwrap(), expected);
            }
        } else {
            rejected += 1;
            assert!(matches!(
                inferred,
                Err(Error::Mismatch | Error::OccursCheck)
            ));
            assert_eq!(u.binding_count(), 0);
        }
    }
    assert!(accepted > 30 && rejected > 30);
}

#[test]
fn opaque_nominal_terms_remain_distinct_and_work_as_generic_arguments() {
    let universe = Universe::new([
        Header {
            id: "read".into(),
            kind: Kind::Opaque,
            parameters: 0,
        },
        Header {
            id: "create".into(),
            kind: Kind::Opaque,
            parameters: 0,
        },
        Header {
            id: "identity".into(),
            kind: Kind::Function,
            parameters: 1,
        },
    ])
    .unwrap();
    let mut solver = Unifier::new(&universe, Limits::default()).unwrap();
    assert_eq!(
        solver.unify(&[(nominal("read", vec![]), nominal("create", vec![]))]),
        Err(Error::Mismatch)
    );
    let instantiated = solver
        .instantiate("identity", &[parameter("identity", 0)], None)
        .unwrap();
    solver
        .unify(&[(instantiated[0].clone(), nominal("read", vec![]))])
        .unwrap();
    assert_eq!(
        solver.ground(&instantiated[0]).unwrap(),
        nominal("read", vec![])
    );
}

#[test]
fn resource_nominal_identity_is_finite_and_distinct_from_copyable_opaque_types() {
    let universe = Universe::new([
        Header {
            id: "file".into(),
            kind: Kind::Resource,
            parameters: 0,
        },
        Header {
            id: "directory".into(),
            kind: Kind::Opaque,
            parameters: 0,
        },
    ])
    .unwrap();
    let mut solver = Unifier::new(&universe, Limits::default()).unwrap();
    assert_eq!(
        solver.unify(&[(nominal("file", vec![]), nominal("directory", vec![]))]),
        Err(Error::Mismatch)
    );
    assert_eq!(
        solver.ground(&nominal("file", vec![])).unwrap(),
        nominal("file", vec![])
    );
    assert!(
        solver
            .ground(&nominal("file", vec![scalar(Scalar::Int)]))
            .is_err()
    );
}
