# Native list loops and execution measurements

Introduced in experimental package 0.19. Public ordered [list/function-value rules](FUNCTION_VALUES.md) and [closure rules](CLOSURES.md) remain. [ADR 0020](DECISIONS/0020-native-list-loops.md) records the implementation choice. These are native helpers inside the development interpreter; ORIGIN's typed IR/native/Wasm backend and broad comparative performance goals retain their full scope.

## Ordered execution with fewer copies

The immutable actual ORIGIN `std:list` source retains generic map/filter/fold signatures and delegates to private compiler-owned native loops. Each operation evaluates input/state/callback arguments once, then visits elements in order. Map calls once per input and preserves length; filter calls once and retains selected original values in order; fold is a left fold with the initial state as its empty identity. Empty map/filter invoke no callbacks. Named and capturing callbacks share the checked call/propagation boundary implementation.

Owned temporary list elements can be moved into map/fold frames without observable caller aliases. Filter gives the predicate an independent copy and retains its own input value. Each capturing callback still starts with private copied capture values. Outputs append to one bounded vector rather than rebuilding every previous prefix. This removes the helper's quadratic prefix-copy work for fixed-size mapping/filtering; callback work, large copied values or a growing fold state can still dominate or become quadratic. Source wrappers and callback bodies retain their normal copy semantics.

The first trap stops before later callbacks. A callback's Result Err remains an ordinary value; map does not implicitly propagate it. Already performed host effects remain visible and using-owned resources close on all exits. Entry/bootstrap/finalizer and resource-escape restrictions are unchanged. Native helper names cannot be called/exported/referenced from user modules. Profiling supplies no authority and does not add a source-level clock API.

Every native iteration consumes fuel even when a callback body is empty. Output append checks logical weight (4 MiB), element count (65,536) and depth (64) incrementally, before retaining an invalid result. Cumulative value work remains 64 MiB and fuel remains 10,000. Changing the algorithm changes budget consumption, so exact legacy success thresholds/first-limit locations are not compatibility guarantees. Normal results and callback order within common bounds are compared directly. There is no atomic publication or OS sandbox claim.

## Explicit callback contracts and effects

The closed builtin descriptor now supports `return`, `list_of` and `callable` type rules and optional nonempty `callbacks`, naming zero-based callback argument indexes. Private map/filter use `[1]`; fold uses `[2]`. Return rules select the actual typed Fn result rather than introducing Any. The compiler checks the callable's ordered input/result signature against input element/state types; the independent client interprets these descriptors against the rigid public source headers.

The trusted source wrapper's named callable argument has reference/dependency role `callback`. There is one reference at its source token, with normal source binding identity and checked rename rules. Effect revision 0.7 distinguishes `dispatch: "value_call"` and `dispatch: "native_callback"` in each indirect site. Both reach the conservative whole-snapshot callable target union, including named references and closure literals. Native loops add no ninth host-effect tag; their callbacks' existing effects are propagated. Unknown dispatch/rule shapes are rejected by current consumers rather than silently treated as pure.

## CLI and Rust measurements

```powershell
target/debug/origin.exe project-run examples/performance/lists.origin --metrics --json
target/debug/origin.exe run examples/hello.origin --metrics
```

With `--json`, an execution which actually starts includes optional `metrics` on success or runtime failure. Compile/load/authority-setup failures have no execution measurements. Human program stdout is unchanged; requested measurements go to stderr. Duplicate flags and metrics on check/inspect/effect queries are rejected. Rust clients use `Compilation::run_measured()`, `ProjectCompilation::run_measured()` or `run_measured_with_io(host)`, returning a result and metrics together even on a runtime error.

| Metric | Meaning |
| --- | --- |
| `steps` | Successfully consumed interpreter fuel, including one step per native iteration; at most 10,000 |
| `value_work` | Successfully charged logical value-work units; includes value weights/name/copy handling, at most 64 MiB of units |
| `peak_depth` | Maximum interpreter evaluation depth, at most 96 |
| `named_calls` | Named source function bodies entered, including bundled wrappers; excludes builtin operations |
| `closure_calls` | Closure bodies entered after private frame preparation |
| `native_callbacks` | Native-loop callback invocation attempts; frame/work failure can occur before body entry |
| `elapsed_ns` | Observed elapsed execution nanoseconds, saturated to unsigned 64-bit range |

Value work is neither physical allocation/copy bytes nor CPU cycles/RSS. Evaluation depth is not host-stack bytes. Elapsed time includes runtime setup/function-index construction, execution and resource cleanup; it excludes source loading/type checking, CLI startup and JSON/output transport. Host IO can contribute to elapsed time. Internal measurements are collected consistently for normal/profiled execution; the flag controls transport. The runtime builds an immutable source-function lookup index once per execution rather than scanning every declaration per callback.

## Reproducible comparison evidence

`experiments/collections/reference.origin` preserves the exact pre-native 0.18 library bytes, SHA-256 `3505b23b4164b105bf8bc28201ff13c461efff9d9742d53c7302ead8c6b023ba`. It remains a normal source implementation, not a performance shortcut or altered correctness baseline.

`python -X utf8 tools/native_lists_demo.py` compares 40 seeded paired map/filter/fold cases with independent Python output/order/snapshot oracles. It checks type-rule interpretation, callback effects/dispatch, private boundaries, success/failure measurements and Unicode CLI/LSP readonly/rename/broken-repair behavior. Both paths retain normal resource/fuel/work limits. Rust regressions additionally cover alias isolation, Result/callable outputs, callback traps, output/depth/fuel failures and real reader cleanup.

Release measurements use sizes 16/32/64/128, two warmups per path/size and nine samples with alternating native/reference order. Correctness and deterministic counter relationships are assertions; timing ratios are observations without a pass threshold. Raw execution times, separate inclusive CLI wall times, min/median/max, source hashes, binary hash/version, Rust and machine environment are saved to the run's `samples/measurements/lists.json`. This comparison concerns fixed-size Int increment mapping inside this interpreter, not cross-language speed, native compiler performance, general list workloads or production latency.

The full gate is `python -X utf8 tools/verify.py`. Each run retains a byte-verified `source.zip` matching its initial source manifest, with normalized archive metadata, plus log/artifact/debug/release binary hashes. Source archive entries are confined to the workspace and checked again after writing. The gate still rejects changed source during verification. Archives preserve paths/bytes, not Git history or original permissions; rebuilding on another host is not asserted bit-identical. Binary hashes identify the observed build, while preserved source/locked dependencies/environment make further reproduction reviewable.

Current wire revisions: syntax 0.14; standalone semantic/inspection/rename 0.16; project families 0.13; recovery 0.10; effects 0.7; diagnostics/execution 0.13. Format remains 0.3. Syntax/recovery also correct a schema gap for the already serialized `qualifier: null` of an unqualified named function reference. Consumers must check revisions.
