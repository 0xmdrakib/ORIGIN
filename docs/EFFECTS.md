# Conservative host-effect queries, current revision 0.7

Status: implemented provisional analysis of checked ORIGIN snapshots. It answers which supported host operations a script or named function may attempt through resolved calls. It supplies useful machine inspection and authority planning without changing source syntax, types, runtime behavior or grants. The query was introduced in 0.10. Canonical propagation (0.12) and passed authority (0.13) are separate experiments; permanent effects and resource ownership remain open; see [ADR 0010](DECISIONS/0010-host-effect-query.md).

## Use

```powershell
target/debug/origin.exe effects examples/algorithms.origin
target/debug/origin.exe project-effects examples/effects/main.origin
target/debug/origin.exe project-effects examples/errors/file_main.origin
python -X utf8 tools/effects_demo.py
```

Both CLI commands always return JSON on success. Optional final `--json` selects machine diagnostics for failure; ordinary usage errors still exit 2. A query requires a completely checked source/import graph and never executes the program, performs its data IO, or accepts grant flags. Source loading still reads explicitly requested source files under ordinary project rules. Host APIs expose `Compilation::effects()` and `ProjectCompilation::effects()`.

The effects example imports helpers that can read/create files, but calls only `square`; its entry has buffered output and `potential_grants: []`. The actual file batch calls both IO wrappers and reports `potential_grants: ["read", "create"]`. This is an advisory upper bound on kinds of attempted operations, rather than permission, a successful-operation prediction, or a set of specific paths. Hosts continue to choose explicit roots under [IO.md](IO.md).

## Closed effect universe

| Tag | Source of a direct site | Meaning |
| --- | --- | --- |
| `buffered_output` | `print` | May append to the interpreter's buffered print output |
| `file_read` | Private IO/FS read operations | May attempt the host's UTF-8 read operation |
| `file_create` | Private IO/FS create operations | May attempt exclusive new-file creation/write |
| `authority_read` | Private FS read-root acquisition | May acquire configured read authority at entry |
| `authority_create` | Private FS create-root acquisition | May acquire configured create authority at entry |
| `authority_narrow` | Private FS read/create scope operations | May narrow a passed directory authority |
| `resource_close` | Implicit using-owner release | May release an acquired read/write resource |
| `resource_finish` | Private writer finalization | May attempt file synchronization and explicit finish |

Public IO/FS wrapper functions propagate their private native effects through ordinary call edges. Classification uses compiler-resolved builtin contracts, not spelling in comments, strings or unrelated names. An exhaustive Rust match requires a classification decision when a new intrinsic is added.

This universe deliberately excludes arithmetic traps, divergence, allocation/value work, local mutation, compiler source loading and the query command's own JSON output. Empty host effects do not mean pure, total, deterministic, trap-free, memory-safe or suitable for sandboxing. A recursive function or division by zero can have an empty set. Buffered output may be discarded after a trap; a read/create attempt can be denied, fail, or never occur on the selected path.

## Analysis rules

Each named ORIGIN function has a node, including unused functions and bundled wrappers. The designated entry also has one script node. Imported files cannot contain executable script statements, so no other script node is needed. Constructors are data operations; any function calls inside their initializers retain the enclosing function/script owner.

For node `n`, the direct set is the union of its effectful intrinsic call sites. Its transitive set is the least solution of:

```text
effects(n) = direct(n) union effects(callee) for each direct or conservative indirect edge in n
```

All syntactic calls are included: both `if` branches, every match arm, loop bodies, short-circuit operands and code after an assertion that may trap. Constant conditions are not folded for this query. Thus `if false { io.read_text("input"); }` still contributes file_read. Unused functions are analyzed independently but contribute to entry effects only if the entry syntactically reaches them. Merely importing `std:io` does not create entry grant requirements.

Recursion and cross-file cycles use an iterative backward worklist over direct caller edges. Sets only gain bits from the eight-element universe; cycles reach a finite fixed point. A separate iterative traversal computes entry reachability. The solver does not recursively traverse the call chain or materialize every node's transitive callee list. Retained graph/output structure grows with declarations, direct call sites and source bytes, rather than all transitive paths. Ordered-map lookup, sorting and compilation have their own costs; this is an algorithmic structure, not a measured throughput or memory benchmark.

Function values are covered since 0.17: every indirect caller reaches the whole-snapshot union of address-taken source functions and all closure literals, irrespective of signature or reachability. References alone are not calls. `function_value_targets` is reported once; `indirect_calls` explains each binding/span. An internal shared hub avoids duplicating the target union in graph storage. Borrowed/mutable closure forms, FFI, handlers and dynamic module loads require further explicit coverage; unknown callees must not silently become effect-free. The current analysis relies on checked compiler reference/owner invariants. It is not accepted as executable or editable semantic authority.

## Versioned report

The current family is **`origin.effects/0.8`**, specified in [effects.schema.json](schemas/effects.schema.json). It was introduced as revision 0.1 in package 0.10 and expanded in 0.13.

| Field | Meaning |
| --- | --- |
| `context` | `standalone` or `project` |
| `analysis` | Exact tag `conservative_syntactic_calls_and_callable_values` |
| `function_value_targets` | Sorted unique resolved source IDs for all address-taken functions and closure literals |
| `nodes[].indirect_calls` | Source-ordered `{binding, span, dispatch}` sites, each reaching every function-value target |
| `effect_universe` | Ordered closed array of the eight tags above |
| `sources` | Exact UTF-8 source map, including reachable bundled source |
| `entry_module`, `entry_node` | Source module and script root for this analysis |
| `potential_grants` | Entry's possible `read`/`create` grant kinds, in that order |
| `nodes` | Ordered function/script summaries and direct explanatory graph |

A node contains `id`, `path`, `name`, `kind`, nullable `declaration`, `entry_reachable`, `direct`, `transitive`, `calls` and `sites`. Functions reuse semantic declaration IDs and their exact name-token spans. The script uses the existing script scope ID and no declaration token; its display name is `<script>`. Standalone reports use source key `<source>` and root ID `script`; project roots use `<entry>#script`. Imported declaration IDs remain project-qualified. IDs are snapshot-local, not persistent across source changes.

`calls` contains source-ordered `{target, span}` sites for resolved ORIGIN functions, including standard-library wrappers. `sites` contains source-ordered `{target, span, effect, authority, authority_argument}` entries for effectful intrinsics. Other intrinsic calls produce no tag in this host universe and are omitted. These arrays are static call sites, not execution order or trace counts. Repeated call sites remain visible, while solver edges are deduplicated. Nodes sort by path, declaration start (script first), then ID. Effect sets have canonical universe order with no duplicates.

All spans are half-open UTF-8 bytes within the node's source. The source map permits exact snapshot comparison and byte decoding. A client can follow call edges to native sites to explain a transitive effect; no quadratic collection of witness paths is embedded. The schema checks envelope/type/set shapes; compiler/tests additionally enforce target resolution, source spans and fixed-point relationships.

## Editor query

Initialization advertises `capabilities.experimental.originEffects: true`. `origin/effects` requires an empty parameter object `{}` and returns the same project report for current synchronized overlays and closed-file disk sources. It rebuilds/checks the graph; broken dependencies or lost synchronization fail with -32803. Unsupported parameter filters, null and arrays fail with -32602. Repair and close restore the correct current result.

This extension returns compiler byte spans, unlike standard LSP features' negotiated line/character positions. Exact sources accompany them. It neither applies edits nor grants or executes IO. It is synchronous, with the same source/graph and outgoing-size limitations as the existing adapter. See [EDITOR.md](EDITOR.md).

## Evidence and remaining work

Tests compare 120 generated function graphs (1,228 independently checked function summaries) with a separate reachability oracle, handle a 2,000-function chain, and cover cross-file cycles, identical function names, unused IO, constructors, skipped branches, Unicode/CRLF, renames, pure host-intrinsic classification and traps outside the universe. A golden report is captured from actual CLI output. The independent client checks CLI and framed LSP results, source ownership, repair, close, denied/unused authority and deliberate static over-approximation against actual empty IO traces. See [PROGRESS.md](PROGRESS.md) for executed full-gate evidence.

The local contract audit now checks schema-valued `additionalProperties`, including source maps. It still is not a full draft-2020-12 validator. No effect annotations, purity checker, polymorphic effect types, contract enforcement, complete authority dataflow, path analysis, resource cleanup, cancellation or behavior-equivalence proof is introduced. These remain requirements and research work, rather than implied guarantees of a green query.

## Authority-aware sites in 0.13

`authority` is `none` for buffered output, `ambient` for legacy IO, `entry` for root acquisition and `argument` for passed FS operations. `authority_argument` is 0 for passed operations and null otherwise. These are native site classifications, not a proof that a caller's argument came from a particular scope. `potential_grants` includes read/create when the entry reaches the corresponding file operation or acquisition tag. Unreachable standard wrappers remain in the complete graph but do not enlarge entry requirements. Explicit versus compatible enforcement belongs to the host, not this query. See [AUTHORITY.md](AUTHORITY.md).

Package 0.15 includes native open/line reads in file_read, and implicit source-owned close sites targeting `implicit:close_read`. These close sites use the using keyword's exact byte span, its enclosing function/script and authority source `resource` with no argument index. Direct sites stay source ordered. Closed acquisition paths remain conservatively represented even when runtime open fails. The new seven-tag revision 0.3 does not add general effect types or a lifetime proof; [RESOURCES.md](RESOURCES.md) defines the enforced resource subset and actual retained traces.

Package 0.16 adds writer open/chunk operations to file_create, explicit finish to resource_finish and source-owned writer release at implicit:close_write. The closed universe has eight tags under revision 0.4. Owner checking and runtime cleanup belong to the resource protocol, while this query remains advisory conservative inspection. See [WRITERS.md](WRITERS.md).

Package 0.17 extends the analysis tag and revision for named function values. The shared union deliberately permits false positives; empty host effects still exclude neither traps nor resource/value work. [Function-value rules](FUNCTION_VALUES.md) define the exact coverage and bounds.

Package 0.18 adds `closure` nodes with their own direct/transitive body effects and implicit resource sites. Constructing a closure alone is not a call edge; an indirect site conservatively reaches all anonymous and referenced named code IDs. The analysis tag now names callable values. Capture provenance is source-derived semantic data. See [CLOSURES.md](CLOSURES.md).

Package 0.19 marks trusted native callback arguments with role callback and dispatch native_callback; ordinary local invocation uses value_call. Both conservatively reach all callable code targets. Native list work has no new host-effect tag and profiling is outside the source language API. Descriptor callbacks are independently interpreted against checked source types. See [NATIVE_LISTS_AND_METRICS.md](NATIVE_LISTS_AND_METRICS.md).
