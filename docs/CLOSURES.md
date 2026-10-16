# Explicit immutable closures

Introduced in experimental package 0.18, extending [function values](FUNCTION_VALUES.md). [ADR 0019](DECISIONS/0019-explicit-closures.md) records the reversible choice and alternatives. The full rich-reusable-code, performance, security and human/agent requirements remain in [EXECUTION_PLAN.md](EXECUTION_PLAN.md).

## Creation and invocation

```origin
var offset = 3;
let add = fn [offset](value: Int) -> Int {
    return value + offset;
};
offset = 9;
print(add(2));
print(add(2));
```

This prints 5 twice. A closure takes a snapshot of each explicitly listed value when the expression executes. Subsequent writes to the original binding do not change that snapshot. Each invocation starts with private copied capture values and its own parameters/locals. Captures cannot be assigned directly, including field/index updates; use `var local = captured;` to change an independent copy. Copyable native authority retains its existing shared rights, epoch and host budgets.

Syntax is `fn [capture, ...](parameter: Type, ...) -> ResultType { body }`. Empty `[]` is required for a non-capturing anonymous closure. Parameters have explicit types; omitted results mean Unit, matching named declarations. The existing structural invariant Fn type applies. A closure can be passed, returned, stored in copied aggregates/lists and assigned to a matching callable var. Call it through a named binding/parameter under the existing function-value invocation rules.

Captures name already visible local/parameter/pattern/resource-scope bindings; resource values themselves are rejected. Capturing the same binding twice, an absent binding or a module alias fails E0292. Named functions, builtins and module aliases remain accessible through their existing direct source rules and do not need capture environments. Other enclosing/script/caller value bindings are invisible unless listed. No implicit capture or access to a later declaration is introduced.

Captures are immutable inside the body even if the original is a var. Parameters cannot shadow captures; existing active-binding/function-name collision rules apply. Nested closures list their own captures and may snapshot an enclosing parameter/capture/local. Repeated execution of one literal creates distinct environments with the same source code identity. There is no shared mutable environment, mutable capture syntax, self-capture, borrowed capture or bound-method feature in this experiment.

## Types and control flow

Parameter/result annotations are resolved in the enclosing lexical type-parameter environment. A generic factory may return `fn [value]() -> T { return value; }`, preserving the enclosing rigid T identity. Closures declare no independent generic parameter list; their values are monomorphic in the factory invocation. Bounded generic inference sees the complete annotated callable signature. There is no inferred Any/default type.

The body has a fresh function control-flow boundary. Non-Unit fallthrough fails E0202; break/continue cannot target an enclosing loop. Result `?` uses the closure's own canonical Result return type, never its creator's type. Returning an Err from a callback is an ordinary returned value to map/filter/fold; list helpers do not implicitly propagate it. Arguments evaluate left to right before the closure's propagation boundary begins. A trap still terminates execution and discards buffered output, while physical host effects and all-exit cleanup retain their existing rules.

## Authority and resource safety

Capture types and callable parameter/result types cannot contain resources or acquisition envelopes, including nested/generic containers. E0271 prevents hiding a reader/writer borrow in an escaping environment or signature. Direct non-generic resource-borrowing helpers remain available from a closure body. A closure can own a fresh using scope and must follow the same writer finish obligation as a named function.

Opaque read/create authority can be captured explicitly. Its representation remains private and unprintable; copying never widens rights or resets budgets/revocation. Closure creation does not acquire authority. Entry-only bootstrap stays forbidden in closure bodies, including closures created by the entry script. Intrinsic/bootstrap/finalizer references retain the function-value restrictions. Owner-only finish cannot be delegated through a resource capture.

E0293 rejects assignment to a captured binding/path. E0294 reports capture/parameter count or nested-closure limits. Runtime code, values and environments have no source-visible pointer, constructor or serialization boundary. Closures and containers containing them remain non-printable/non-equatable.

## Source-derived capture metadata

Every checked semantic model has required `closures`, empty where no literals occur. Each descriptor records:

| Field | Meaning |
| --- | --- |
| `symbol_id` | Anonymous source declaration ID at the `fn` keyword |
| `creator` | Enclosing script/function/closure owner where the environment is created |
| `keyword`, `body` | Exact half-open UTF-8 source spans |
| `captures` | Source-ordered `{symbol_id, span, ty, mode: "copy_immutable"}` |

Anonymous symbols use kind `closure`, display name `<closure>`, ordered parameter types and a result type like named-function symbols. Their code identity is distinct from each runtime environment. Capture-list references target original source bindings with role `capture` and creator ownership. Body reads target the same binding IDs with role `capture_read` and closure ownership. Captured callable invocation remains `indirect_call`. There is no synthetic duplicate declaration to rename separately.

Checked rename preserves mapped callable types, capture IDs/types/modes, creator/body spans and reference roles. Renaming an original binding updates its declaration, capture tokens and captured reads, including generic T references. Collisions remain compiler errors. The anonymous `fn` declaration is read-only for rename; its named value binding and parameters can be renamed normally. LSP hover distinguishes original mutable bindings from their immutable snapshots and describes anonymous declarations. Definitions/references navigate to original bindings.

## Effects, execution and bounds

Effect revision 0.6 adds closure nodes and includes every closure literal in `function_value_targets`, alongside explicitly referenced named functions. Each indirect caller conservatively reaches the whole checked-snapshot union of those code IDs, regardless of signature or creator reachability. Merely creating a closure adds no call edge or body effect to its creator. A closure's own direct/transitive summary includes its body calls and implicit resource close sites. The shared graph hub/fixed point remains; the analysis tag is `conservative_syntactic_calls_and_callable_values`. This is a visible over-approximation, not a purity or execution guarantee.

The interpreter borrows immutable closure AST bodies for the duration of execution and registers them by relocated source keyword position. It does not clone bodies per environment. Private immutable Arc environments hold snapshot values; invocation copies those values into a private frame. Immutable snapshots cannot create mutable environment cycles in this subset. These host structures do not commit ORIGIN's native layout, ABI, closure allocation or general memory model.

Limits: 32 captures, 32 parameters, 16 nested checked closure bodies, existing type nesting 32, runtime value depth 64, capture logical weight 4 MiB, cumulative value work 64 MiB and execution fuel 10,000. Capture weight/depth are checked before allocating copies. Cached immutable environment weight/depth participate in aggregate and work limits; sharing does not reset logical budgets. All checks run on the ordinary test stack. Optimized native capture representation, precise flow/effects, borrowed/mutable closures and performance comparisons remain separate work.

Current wire revisions: syntax 0.14; standalone semantic/inspection/rename 0.16; project families 0.13; recovery 0.10; effects 0.7; diagnostics/execution 0.13. Format remains 0.3. Unsupported request revisions are rejected.

## Executable evidence

`examples/closures` composes captured mapping/filtering/folding, a returned closure and a generic factory across files. `python -X utf8 tools/closures_demo.py` independently compares 40 seeded snapshot/order cases, exact capture/source/effect relationships, boundary failures, checked rename and Unicode LSP immutable hover/readonly/broken-repair behavior. Original files are preserved. Rust regressions cover repeated creation, nested/generic factories, aggregate isolation, control-flow/propagation boundaries, capture/type/size/depth failures and mapped generic edits. Real IO tests exercise captured authority with independently owned readers and cleanup after a captured callback traps. `python -X utf8 tools/verify.py` supplies the unchanged-manifest full gate and authoritative report/counts.

Package 0.19: Native list callbacks retain private capture frames, exact Result boundaries and resource escape/cleanup rules. Output assembly moves owned temporaries where unobservable; timing and logical work are measured separately. Native dispatch remains visible in effect queries. See [NATIVE_LISTS_AND_METRICS.md](NATIVE_LISTS_AND_METRICS.md).
