# Direct structured IR execution

Package 0.22 adds a direct evaluator for the full currently checked structured IR subset. It dispatches operation/function/field IDs and indexes local frame slots, without reconstructing or traversing a source AST and without an AST fallback. The AST interpreter remains the default reference runner; `--ir-reference` retains the separate lowering roundtrip.

```powershell
cargo run --offline --locked -- run examples/algorithms.origin --ir-vm --metrics --json
cargo run --offline --locked -- project-run examples/writers/main.origin --ir-vm --explicit-io --allow-read INPUT_ROOT --allow-create OUTPUT_ROOT --metrics --json
```

The engine options `--ir-vm` and `--ir-reference` are mutually exclusive and apply to run/project-run and the project test workflow. Check, inspection, recovery and IR query commands do not execute programs. The Rust entry points are `CheckedIr::run()` and `run_measured_with_io(host, VmLimits)`. Checked IR still comes only from checked source; serialized IR documents cannot be loaded or promoted to executable authority.

## Execution boundaries

The evaluator consumes the operation/type/slot/function/declaration tables introduced in [TYPED_IR.md](TYPED_IR.md). Named call targets and local bindings use numeric indexes; field payload storage still uses the shared value representation. Generic bodies execute with the existing erased runtime behavior. Explicit/locally inferred arguments and rigid types remain in IR for future specialization/targets.

Each invocation owns an indexed `Vec<Option<Value>>` frame. Parameter/capture slots are initialized once, lexical blocks clear their declared local/iteration/pattern/resource slots on every exit, and inactive/cleared slot reads fail an internal invariant. Closures store a code ID and immutable copied capture values. Invocation prepares private copied captures, preserves the reference's sorted capture-copy charging order, and uses direct code IDs for both source calls and native map/filter/fold callbacks.

The AST and IR evaluators share the value/UTF-8/collection/host-IO/metering kernel and ordered native list loops. Their source control dispatch, frame access, calls, closure environments, branches, mutation paths and resource scope handling are separate. Native protocol record construction uses sealed compiler-owned names rather than searching an AST registry. This is meaningful control-evaluator comparison, not two independent implementations of every primitive or filesystem operation.

Left-to-right operands/arguments/initializers, short-circuit Boolean operations, match selection, named-path borrowing, copied values, checked arithmetic/indexing and buffered output remain. Expression/statement/block boundaries preserve existing fuel/depth/logical-work charging, including else-branch and empty-constructor behavior. Runtime traps discard buffered output; physical IO and its host ledger remain observable.

Using-owned readers/writers retain all-exit release, explicit successful writer finalization and primary-error-preserving abort. Source root acquisition remains entry-only. Execution snapshots the host resource checkpoint and closes only resources acquired afterward as a backstop; resources that the host already owned are preserved. Existing host authority, revocation, path containment, byte/operation/resource budgets and explicit-IO policy remain in force.

## Frame admission and reporting

`VmLimits { live_slots }` defaults to **65,536** simultaneous allocated frame slots across the script and active named/closure invocations. A frame reserves all of its function's declared slots, including inactive branch locals. The evaluator checks the aggregate count before allocation, uses fallible vector reservation, releases capacity after a call, and reports E0320 on quota/allocation failure. Source and CLI requests cannot raise the limit; trusted Rust hosts can choose it explicitly.

This is an engine-specific allocation admission policy. A large mostly inactive frame can run in the AST reference yet exceed a deliberately small VM quota. No fallback hides that rejection. Arguments are evaluated and charged before callee-frame admission, preserving earlier effects. If admission fails inside using, its owned resource still closes/aborts; the primary quota diagnostic remains.

Execution and diagnostics envelopes advance to **0.14** for optional `vm: { live_slot_limit, peak_slots }` observations. VM runs include these observations on success/runtime failure, independently of the optional `metrics` flag. Compile/load/lowering/grant-setup failures have no VM execution observations. Existing AST/reference-run envelopes omit `vm`. Consumers independently check peak <= limit in addition to closed schema shapes. IR queries remain 0.1; other source/semantic/effect wires are unchanged.

`peak_slots` counts allocated slot cells, not live initialized values, captured environments, payload memory, allocator overhead or exact heap usage. Existing value work/size/depth and synchronous host limits are separate. Neither this quota nor the evaluator provides OS process isolation or a total CPU/heap guarantee.

## Verification and observations

The Rust corpus now compares direct evaluation for every example admitted by the project loader and 64 generated generic/closure/list programs. Focused cases compare outputs or complete diagnostics and all logical metrics, excluding elapsed time: loops/scopes, fields/indexed stores, nested data, function references, closure copies, generic factories/cycles, propagation, Unicode indexing, short-circuit operations, overflow, fuel and depth traps. Inclusive quota/reuse tests exercise both limits and repeat runs. A quota failure after opening a writer proves abort/prefix behavior and preservation of a preexisting host resource.

The independent `tools/vm_demo.py` checks 48 seeded output/metering pairs against Python arithmetic oracles. Eight physical IO pairs cover successful finish, returned row error, invalid UTF-8, assertion trap, missing finish, fuel, break and continue, comparing actual file bytes, diagnostics, metrics and effect ledgers in separate fresh roots. CLI tests verify explicit selection, observation fields and rejected duplicate/conflicting flags.

Release observations compare this package's AST and direct IR evaluators on one call/slot workload at sizes 32, 64 and 128, with two warmups and nine alternating samples per path. Per-run raw JSON samples and `samples/measurements/vm.json` retain elapsed times, medians, environment and release binary SHA-256. No timing threshold decides correctness. The elapsed interpreter interval includes evaluator setup/execution/cleanup and excludes source checking/lowering, process startup and JSON transport. These narrow observations establish neither end-to-end compile/startup gains nor a fastest-language/native-backend result.

The representation/evaluator remain provisional. Native/Wasm target mappings, target ABI/layout, broader performance/memory/latency comparisons, concurrency/cancellation and the full application/ecosystem acceptance work remain attached to the full execution plan.

Revision 0.2 adds snapshot List/Text iteration with immutable indexed binding slots, per-element metering and lexical cleanup on all body exits; native compilation is available separately through [NATIVE_RUST.md](NATIVE_RUST.md). See [ITERATION.md](ITERATION.md).
