# Function values and ordered list helpers

Introduced in experimental package 0.17. These reversible rules implement the first reusable-code package in [EXECUTION_PLAN.md](EXECUTION_PLAN.md). [ADR 0018](DECISIONS/0018-function-values.md) records alternatives. The language working name remains ORIGIN and source extension `.origin`.

## Source rules

```origin
fn square(value: Int) -> Int {
    return value * value;
}
fn apply(operation: Fn(Int) -> Int, value: Int) -> Int {
    return operation(value);
}
let operation: Fn(Int) -> Int = fn square;
print(operation(6));
print(apply(fn square, 7));
```

The example prints 36 and 49. `Fn(A, B) -> C` is an invariant structural type with ordered inputs and one result. `Fn() -> Unit` has zero inputs. `Fn` cannot name a nominal declaration or type parameter. Function types share the existing nesting bound of 32 and accept at most 32 parameters. Omitted declaration results remain Unit; function-value types require an explicit arrow and result.

`fn name` and `fn alias.name` explicitly create a value referring to an ordinary source function. Creating/copying a reference does not execute its body or capture locals. References can be passed, returned, reassigned in a matching var, or stored in copied lists/records/enums. A function declaration still cannot read script or caller locals. Values and containers containing them are neither printable nor equatable. They have no source-visible pointer, constructor or serialization API.

Call a value through a named local/parameter: `operation(value)`. To call a returned/stored value, bind it first: `let operation = item.action; operation(value);`. Anonymous closures with explicit immutable captures extend these rules in 0.18; see [CLOSURES.md](CLOSURES.md). Arbitrary expression invocation, bound methods, variadic arguments, subtyping and effect-polymorphic callable types remain separate work.

Generic references are instantiated once: `fn identity::<Int>`, or `let operation: Fn(Int) -> Int = fn identity;`. The bounded solver constrains the whole callable signature against expected context. Stored references do not retain universal parameters; explicit type arguments on a value call fail E0240. In a higher-order generic call, explicit reference arguments or an enclosing result annotation may be necessary where the available hints do not determine all parameters. There is no implicit Any or guessed default. Function types participate in generic substitution, occurs checks, transactional unification, type-depth/work budgets and mapped checked edits.

## Authority and resources

E0290 rejects intrinsic/constructor references, entry-only authority bootstrap and resource finalizers. These operations require direct calls. E0291 rejects invoking an ordinary non-callable value. Existing arity and exact type diagnostics apply to callback calls.

Function-value signatures cannot contain resources or acquisition envelopes, including nested/generic containers. This prevents a callback signature from hiding an unrestricted borrow or bypassing owner-only finalization. Direct non-generic resource borrowing remains available through named source calls. Copyable opaque authority can be passed explicitly to a function value; native policy and shared budgets still apply. Function references carry no hidden authority or resource capture. A callback trap unwinds its caller's using scopes under the existing cleanup rules; Result propagation ends at the executing function's own boundary.

## Ordered library operations

`import "std:list" as list;` loads immutable actual ORIGIN source at `origin-stdlib:/list.origin`:

| Function | Behavior |
| --- | --- |
| `map<T,U>(values: List<T>, transform: Fn(T) -> U) -> List<U>` | Calls once per element, in source order; preserves length and changes element type |
| `filter<T>(values: List<T>, keep: Fn(T) -> Bool) -> List<T>` | Calls once per element, in source order; preserves order of retained copied values |
| `fold<T,A>(values: List<T>, initial: A, combine: Fn(A,T) -> A) -> A` | Left fold; visits each element once; empty input returns initial |

Empty map/filter perform no callbacks. The first trap ends that call; later elements are not processed. A callback returning Result produces ordinary Result elements, including when `?` returns an error from the callback's own body. Map does not implicitly propagate or stop on those values. Since 0.19, checked source signatures delegate to private native loops which avoid rebuilding prior output prefixes. They retain copied values, ordered callbacks and normal interpreter budgets; arbitrary callback/state copying can still dominate. The original source loops remain preserved for correctness-matched comparisons. Fallible combinators, iterators/builders/native lowering are separate measured work.

## Semantic and effect queries

Syntax records `function_reference`; checked types serialize as `{"Function":{"parameters":["Int"],"result":"Int"}}`. Source references/dependencies use `function_value` for an address-taken function declaration and `indirect_call` for a local/parameter invocation. Type references inside Fn signatures keep their own ranges and owners. Checked rename maps nested callable types and both reference roles. Imported references retain module navigation and qualified declaration identity; callback local names remain local during lowering.

Effect revision 0.6 reports sorted `function_value_targets` once and source-ordered `indirect_calls: [{binding,span}]` per node. Every indirect site conservatively reaches **every source function referenced as a value and every closure literal anywhere in the checked snapshot**, regardless of signature or entry reachability. This deliberately over-approximates forwarding, reassignment, returned values and containers. Taking a reference alone creates no call edge. A shared internal graph hub avoids duplicating the target union per caller; it is not a source declaration or reported node. The fixed point propagates the existing eight host effects through direct and indirect edges. Reports identify this algorithm as `conservative_syntactic_calls_and_callable_values`; they are neither purity proofs nor execution predictions.

Current wire revisions: syntax 0.14; standalone semantic/inspection/rename 0.16; project families 0.13; recovery 0.10; effects 0.7; diagnostics/execution 0.13. Format remains 0.3. Clients must reject incompatible revisions.

## Evidence

`examples/callbacks` composes mapping, filtering, folding, changing result type, generic identity and higher-order apply across modules. `python -X utf8 tools/functions_demo.py` independently compares 40 seeded cases against Python oracles, then checks real CLI types/effects, rejection boundaries, checked function rename, Unicode unsaved callback-parameter rename, virtual library source and broken/repair LSP queries. Source files are preserved. Rust regressions cover generic instantiation, containers, ordering, propagation, non-printability, bounds, conservative union growth and callback cleanup. The full manifest-bound gate is `python -X utf8 tools/verify.py`; its report is authoritative for exact counts and pass/fail.

Native callback descriptors, effect dispatch and measured interpreter execution are specified in [NATIVE_LISTS_AND_METRICS.md](NATIVE_LISTS_AND_METRICS.md). Public signatures and Result handling remain unchanged.
