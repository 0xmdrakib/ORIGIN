# Semantic model and edit protocol 0.18

Status: package 0.31 retains syntax 0.16, standalone semantic/rename 0.18, inspection 0.19, project inspection 0.16, other project families 0.15, recovery 0.12, effects 0.8, diagnostics/execution 0.17, format 0.4, typed IR 0.2, native source 0.2/runtime ABI2 and tests 0.2. Virtual configuration/result remain 0.1. Verified 0.30 script families origin.wasm/0.1 and origin.wasm-result/0.1 with origin.wasm-host/1 remain unchanged. Four separate experimental component 0.1 families add manifest/source/invoke/result under origin.component-host/1; static descriptors are compiler-created, never deserialized executable authority. Every guest integer observation is a canonical decimal string; source_schema_version records diagnostic/execution lineage without labelling transformed payloads as ordinary numeric-wire contracts. Existing native output/signatures remain unchanged. Six transaction families remain 0.1, with exact compiler 0.31.0 regenerated in source-authoritative requests. Private 0.28 backing and separate measurements retain their boundaries. Finalized source-bound reports establish verification status; the archived 0.30 pass does not cover changed 0.31 source.

Intermediate `run-21cohcfn` passed 51 stages and independent component/actual browser audits; [COMPONENT_GUEST.md](COMPONENT_GUEST.md#intermediate-031-evidence) records exact source/archive/capture identities. Subsequent toolbar/Cancel focus amendments await final gate and actual focus/browser proof. Host focus-intent versions and controller/Worker epochs are adapter ownership safeguards, not semantic cross-edit IDs or public wire revisions. No schema/serialized authority changes follow from the focus repair; existing 0.31 records and historical archives retain their original meaning.

The enum experiment introduced syntax/semantic 0.7, project 0.4 and recovery/format 0.3. Package 0.9 advances the affected semantic/project families for private host descriptors, reserved function names, read-only bundled sources and IO execution/diagnostic reports. Earlier record/collection shapes remain. Earlier wire revisions, including pre-IO rename 0.7/project-rename 0.4, pre-enum rename 0.6/project-rename 0.3, pre-record rename 0.4/project-rename 0.2 and earlier rename 0.2/project-rename 0.1, are explicitly rejected; there is no implicit migration. Wire constants live in compiler/protocol.rs.

Package 0.29 extends the shared IO boundary with `virtual_directories`, retaining `directory_handles`. Execution/diagnostics 0.16 and tests 0.1 are historical versions, not implicitly widened. [VIRTUAL_IO.md](VIRTUAL_IO.md) specifies the separate strict host configuration and memory-only snapshot; values/capabilities are not deserialized from that data. Existing native reports omit the optional `virtual_io` field.

## Source authority and snapshots

Source is the reproducible program. `compile(source)` derives token ranges, syntax and semantics together and returns an externally immutable `Compilation`. Its getters expose shared read-only views. The semantic model is never independently edited or loaded as executable truth. `inspect` includes the entire exact source, so a client can bind an edit request to the snapshot without relying on a collision-prone revision hash.

Current source is duplicated in several owned structures and inspection can be verbose. This favors simplicity over memory efficiency. Later, immutable shared text and transport-specific compact DTOs can replace this without introducing competing truth. Project snapshots must eventually include compiler/options/dependency versions as well as text. The project experiment captures every reachable local source dependency; package versions, configurable semantic options and filesystem-atomic snapshot reads are not implemented.

## Wire envelopes

| Schema version | Shape and availability |
| --- | --- |
| `origin.syntax/0.16` | `{schema_version, source, tokens, program}`; successful parsing, even if type checking would fail |
| `origin.semantic/0.18` | `{schema_version, scopes, symbols, records, enums, references, expressions, dependencies, propagations, resource_scopes, closures}`; only fully checked supported input |
| `origin.inspection/0.19` | `{schema_version, source, semantic, analysis_budget}`; public inspection wrapper |
| `origin.diagnostics/0.17` | `{schema_version, diagnostics}` on successful check; failures also include `path`; project-run includes bounded `io` and valid virtual invocations add `virtual_io` |
| `origin.virtual-io/0.1` | Strict data-only host configuration with explicit roots, seeded directories/raw hex files and optional lowerable limits; CLI/native JSON required |
| `origin.virtual-io-result/0.1` | Separate memory-only snapshot of actual sorted directories/files after normal execution or language failure; absent from ordinary native reports |
| `origin.wasm/0.1` | Checked generated Rust for core Wasm, exact target/runtime/host ABI, test-hook classification and decimal-string source/request/response/stack/memory limits |
| `origin.wasm-result/0.1` | Separate one-shot DTO with canonical decimal-string integers, explicit source lineage, bounded actual virtual observations/frames or closed configuration/transport error; never an executable semantic input |
| `origin.component/0.1` | Checked generated Rust for native/core Wasm plus exact component sidecar; separate from existing script source artifacts |
| `origin.component-manifest/0.1` | Exact checked sources, concrete data descriptor graph, nominal Props/State/Event/View/UiError IDs and fixed init/update/view source metadata; inspection only |
| `origin.component-invoke/0.1` | Exactly version/role/typed arguments; expected-type untagged Data and canonical Int64 strings, no caller function/type IDs or authority |
| `origin.component-result/0.1` | Typed inner Ok/UiError or actual source/boundary failure, real Core/frames/deny-all IO plus bridge counters; unavailable transport has no fabricated DTO/ledger |
| `origin.tests/0.2` | Source-bound native test results with execution 0.17 IO definitions; no virtual test-command adapter |
| `origin.execution/0.17` | `{schema_version, output: [text...], io?, metrics?, virtual_io?}`; project-run always includes `io`, standalone run omits it; each element is the rendered argument of one successful print, without the CLI's terminating newline |
| `origin.rename/0.18` | Strict request defined below |
| `origin.rename-preview/0.18` | `{schema_version, symbol_id, base_source, new_source, edits, validation}` |
| `origin.syntax-recovery/0.12` | Separate untyped `{schema_version, source, tokens, program, diagnostics, diagnostics_truncated}`; partial tooling data, never checked compilation |
| `origin.format/0.4` | `{schema_version, base_source, formatted_source, changed, validation}`; non-mutating verified source-format preview |
| `origin.project-apply/0.1` | Exact compiler version, entry, before/after source maps and checked rename ID/name |
| `origin.project-apply-result/0.1` | Resulting sources/action/changed files, pending cleanup and explicit coordination/durability boundary |
| `origin.edit-journal/0.1` | Prepared/committed/restored state and source-authoritative apply request |
| `origin.edit-inspection/0.1` | Retained journal, exact current raw bytes as hex and suggested recovery request |
| `origin.edit-recovery/0.1` | Explicit action with required nullable expected journal and exact inspected current-byte map |
| `origin.edit-recovery-result/0.1` | `{schema_version, result}`; apply-result report or null for control-residue discard |

The formal semantic/inspection and rename request definitions are in `docs/schemas/`. Syntax enum fields are defined by the experimental Rust AST and [LANGUAGE_SPEC.md](LANGUAGE_SPEC.md), with deterministic serialization tests. Diagnostic and inspection golden fixtures are in `tests/fixtures/`. The complete experimental syntax envelope has a JSON Schema definition in syntax.schema.json; broader compatibility and independently validated consumer suites are still needed before public API stabilization.

Versions name both schema family and revision. A client must explicitly accept a version; an unsupported request is rejected. Request fields are strict and unknown fields are rejected. Output consumers may ignore unknown fields but must reject incompatible versions. Changes to meanings, offsets, enum variants, required fields or identifier lifetimes require a revision bump and updated fixtures/docs. No cross-version conversion is currently implemented. Experimental revisions are not a promise of long-term compatibility.

## Semantic records

- Symbols: `id`, `name`, `kind` (`function`, `parameter`, `variable`, `builtin`, `record`, `field`, `enum`, `variant`, `pattern_binding`, `type_parameter`, `opaque`, `resource`, `resource_binding`), `scope`, declaration byte span, `ty`, nullable parameter type list, and explicit `mutable` flag. Function/builtin/parameter/pattern-binding/type/variant/field symbols are immutable; only var bindings are mutable. For user functions, `ty` is the return type; for user values it is the value type, concrete in scripts or instantiated calls; generic bodies retain declaration-owned rigid parameters. Builtins add a non-null `builtin` contract; ordinary declarations use null. Argument-dependent builtin `ty`/`parameters` may be null, with exact relationships specified by the contract. Scalars serialize as strings, Lists as recursive `{"List":TYPE}`, and checked nominal types as `{"Record":{"id":DECLARATION_ID,"name":CANONICAL_NAME}}`. Parsed type annotations instead use `{"Named":{"name":NAME,"qualifier":NAME_OR_NULL}}`; they are unresolved syntax, never checked type truth. See [COLLECTIONS.md](COLLECTIONS.md) for rule semantics and instantiated expression types.
- Scopes: snapshot-local ID, parent scope ID, enclosing function/module owner, and byte span. Prelude is the root; module contains function scopes and the separate script scope; each nested block has a child scope.
- References: token span, target `symbol_id`, enclosing function ID or `module` owner, lexical `scope`, and `read`/`write`/`call`/`type`/`construct`/`initialize`/`pattern` role. Mixed field/index writes reference the root and field declarations; index/RHS expressions have ordinary read/call references. Type annotations and named construction reference their resolved record/field declarations. All targets exist in `symbols`.
- Expressions: source span and inferred type. Parentheses can expand an expression's span; the token stream preserves their exact spelling. There are no persistent expression IDs.
- Dependencies: sorted unique direct `{from, to, kind}` edges derived from references. These are syntactic semantic dependencies in the supported subset, not a whole-program control/data-flow analysis. A consumer can reverse these edges to find direct callers/readers or traverse them for conservative reachability. The LSP adapter exposes resolved definition/reference queries; no dedicated transitive impact-query command is implemented.

Scopes are sorted by start byte then ID, and are not necessarily emitted parent-first. Symbols are sorted by declaration start then ID. References are sorted by start; expressions by start/end; dependencies lexicographically by from/to/kind. BTree-based maps avoid randomized ordering. For the same compiler and wire version, identical source yields identical output. Changing compiler semantics can legitimately require a new schema/version and new golden data.

Non-builtin IDs are `s<declaration-start-byte>`. Function IDs also identify local scopes. Record IDs identify record-owned field scopes; `records` descriptors map each record symbol ID to its source-ordered field declaration IDs. Nested block scopes use `b<opening-brace-byte>`; `prelude`, `module`, and `script` are reserved scope IDs. Builtin IDs `builtin:<name>` have a synthetic `[0,0)` declaration and `prelude` scope. IDs are valid only in the accompanying source snapshot. Whitespace insertion may change many IDs. Incremental persistent identity is an unresolved research question; it is not simulated with global names or hashes.

## Supported transaction: rename preview

Example request for the source `let x = 1; print(x);`:

```json
{
  "schema_version": "origin.rename/0.18",
  "expected_source": "let x = 1; print(x);",
  "symbol_id": "s4",
  "new_name": "answer"
}
```

The compiler checks the request version and exact expected text, then resolves the ID in the checked model. Builtins and invalid/keyword names are rejected. It collects the target declaration and references using symbol resolution, not string search; sorts the disjoint byte edits; preflights output size and assembles a private string in source order; reparses and checks the result; maps old declaration positions through the patch; and compares mapped nominal types, signatures and record field and enum variant/payload membership/order, then verifies that every old reference resolves to its mapped declaration with the same role. Collision-induced name capture cannot be accepted merely because its types still match.

Only after all checks succeed does it return `new_source`, exact `base_source`, ascending text edits and `validation: "reparsed, type_checked, reference_bindings_preserved"`. Comments, strings and unrelated symbols remain untouched. Same-name requests are valid no-ops. Tests cover longer and shorter identifiers, CRLF, Unicode comments, functions, recursion, parameters, independent scopes, nested block scopes, mutable reads/writes, conflicts and stale requests.

This is an atomic in-memory preparation operation. The rename command makes no filesystem writes. The separate 0.26 [disk transaction layer](DISK_TRANSACTIONS.md) recompiles/recomputes checked project rename and compares exact locked base text before writing, with private journals and inspected recovery. The preview itself is not an authorization token, integrity signature, proof of arbitrary equivalence, or a multi-file crash-safe transaction. Its validation statement does not claim tests were run on arbitrary user input. The provided demos separately execute examples. Record type rename leaves rendered values unchanged; field rename deliberately changes printed labels. Binding preservation is not general behavioral equivalence. See [RECORDS.md](RECORDS.md).

## Contracts, effects and future operations

No contract language, general effect type system, ownership analysis, semantic diff engine, persistent edit server or stable cross-edit identity exists. A separate conservative host-effect query is implemented in 0.10; it does not impose type or purity constraints. Future requests could add functions, change signatures, replace expressions or edit components, but must specify allowed constructs, preconditions, expected affected dependencies, required invariants, validation evidence and failure modes. Natural-language descriptions alone are never enforcement.

The project experiment now has immutable source snapshots, reachable dependency inspection and checked cross-file rename preparation; see [MODULES.md](MODULES.md). Its distinct `origin.project-semantic/0.15` records use file-qualified IDs and allow references to declarations in other modules; a client must resolve across the whole project. The standalone `origin.semantic/0.18` contract retains single-file IDs. Project schemas are in project.schema.json, project-rename.schema.json and project-rename-preview.schema.json.

The disk transaction experiment includes concurrent cooperating readers/writers, partial-write rollback and actual process-exit recovery checks; its file-only synchronization and noncooperating filesystem limits remain explicit. Cancellation and collaborative edits retain separate requirements. Across incremental edits, compare explicit origin mappings, syntax anchors and compiler item identities; report ambiguity rather than silently transferring identity. Keep optimized IR separate so transport metadata can be discarded from production artifacts.

## Current diagnostic envelope

Failures in JSON mode include one diagnostic: `severity: error`, stable experimental code, message, half-open byte `span`, one-based `line`/`column`, and nullable `help`; `path` is the input source path for single-file commands, or the normalized module path for loaded project diagnostics (entry IO errors may use the requested path). IO/request errors can have synthetic `[0,0)` spans. Strict checked commands retain one diagnostic. Separate syntax recovery exposes bounded multiple raw diagnostics and an approximate AST under `origin.syntax-recovery/0.12`; it supplies no checked semantics. Formatting previews use `origin.format/0.4`; see [TOOLING.md](TOOLING.md). Usage errors are plain stderr/help with exit 2; clients must inspect the process status before parsing stdout as a result.

The same `Diagnostic` feeds human rendering and machine output. The 0.8 LSP adapter translates byte offsets into negotiated UTF-8/UTF-16/UTF-32 positions; interpreting these raw offsets as UTF-16 positions is incorrect.

## Enum/variant inspection in 0.7

Checked types add `{"Enum":{"id":DECLARATION_ID,"name":CANONICAL_NAME}}`. `enums` maps each enum symbol to source-ordered variant descriptors; each variant maps to source-ordered payload field IDs. Variant/field scopes belong to their enum/variant. Arm scopes use `m<pattern-start-byte>` and contain immutable pattern bindings plus body locals. Type names, selected variants and payload labels are separately resolved references; pattern labels use role `pattern`. Rename maps all nominal IDs, variant/field membership and bindings across source changes. Qualifier references remain project module metadata. See [ENUMS_AND_ERRORS.md](ENUMS_AND_ERRORS.md).

Package 0.8 exposes the same checked project graph through a bounded LSP adapter. Editor-owned unsaved versions, position conversion, rename apply limits and recovery outlines are documented in [EDITOR.md](EDITOR.md). Package 0.9 adds bundled-source virtual navigation and selectively advances the wire revisions above.

## Host IO contracts in package 0.9

Project modules now declare `source_kind` and `read_only`. Bundled `std:io` has actual ORIGIN declaration spans and ordinary nominal type identities; only that module's prelude includes `_origin_io_read`/`_origin_io_write_new`, with serialized intrinsic tags `io_read`/`io_write_new`. Those function names are reserved; user modules cannot invoke the private native contracts. Their signatures use the bundle's exact enum declaration identities. The eleven public intrinsic contracts remain available to all modules.

Execution has its own [schema](schemas/execution.schema.json), shared by optional IO reports in diagnostics. Reports preserve observed effects before traps and do not express static or transitive effects, authorization tokens or rollback guarantees. Exact bundled source participates in rename snapshot validation but cannot be edited. See [IO.md](IO.md).

## Conservative host-effect query in package 0.10

`effects`/`project-effects` and LSP `origin/effects` return the new `origin.effects/0.8` family. Exact source maps accompany declaration-owned function summaries, direct native sites, resolved function calls, transitive closed-host sets and entry reachability. Existing compiler DTOs and rename requests retain their current revisions. Byte offsets and IDs remain snapshot-local; reports cannot be submitted as executable/editable truth. The three-tag scope, ordering, conservative branch rules, fixed point and limits are specified in [EFFECTS.md](EFFECTS.md), with [a formal envelope](schemas/effects.schema.json).

## Generic source identities in package 0.11

[GENERICS.md](GENERICS.md) defines nonempty declaration `type_parameters`, expression `type_arguments`, nominal type `arguments` and source-owned `Parameter {id, owner, index, name}` terms. Ordinary empty arrays are omitted. Type parameter references/rename use the same exact snapshots and mapped identities as other declarations. Old pre-generic rename 0.8 and project-rename 0.5 requests are rejected; inference-variable/session IDs never cross the wire. Formal schemas and independent generic CLI/LSP clients exercise these shapes.

## Source-owned error propagation in package 0.12

Every model includes `propagations`. Operators identify precise question/operand spans, enclosing function, operand/return/value/error types and canonical standard Result variant/field IDs. Their `propagate` references navigate to read-only Result source. Rename validates mapped contracts as well as normal bindings. [ERROR_PROPAGATION.md](ERROR_PROPAGATION.md) specifies these fields, exact error equality, bare-result checks and revised wire families. Diagnostics, execution, format and host-effect envelope shapes remain unchanged.

## Opaque and entry-only metadata in 0.13

Opaque types serialize as `{"Opaque":{"id":DECLARATION_ID,"name":CANONICAL_NAME}}`, with no payload/constructor. Syntax programs always include an `opaques` array of source declarations. Standard root function symbols carry optional `entry_only: true`; false is omitted. Compiler checking and mapped rename validation preserve these restrictions. Project scopes and nominal IDs still use exact source ownership. `std:fs` is immutable source and participates in snapshots with `std:io` and `std:result`. Execution reports distinguish explicit/compatible authority policy and ordered bounded authority/file events; effects use six tags and authority-source/argument fields. [AUTHORITY.md](AUTHORITY.md) supplies exact current contracts and migration revisions.

Package 0.14 adds required scoped-backend identity to execution/diagnostic IO reports, advancing those families to 0.10. Other compiler/source/query revisions remain unchanged. See [NATIVE_FILESYSTEM.md](NATIVE_FILESYSTEM.md).

## Resource scopes and borrows in 0.15

Checked types add finite `Resource {id,name}` nominal nodes. Programs expose resource declarations, while checked models require `resource_scopes` with exact keyword/initializer/body/else spans, owner/binding/error-binding IDs, protocol types and release invariants. Value references to resource leaves use role `borrow`; the using keyword uses role `resource` to its immutable declaration. Project qualification and checked rename preserve these lifetime identities, types and source ranges. Native runtime labels remain separate audit identities, not semantic IDs or transferable credentials. [RESOURCES.md](RESOURCES.md) specifies current wire revisions and independent consumers.

Package 0.16 scopes add read/write protocol and finalization obligations with exact corresponding resource/open/error types. Standard finish symbols carry optional `resource_finalizer: true`; false is omitted. Mapped rename compares both obligations and flags. Runtime resource summaries distinguish finished/failed/aborted writers and byte totals; these labels remain separate from source declaration IDs. See [WRITERS.md](WRITERS.md).

## Callable metadata in package 0.17

Checked Function types recursively carry parameter/result types. `function_value` references target resolved source declarations; `indirect_call` references target typed local/parameter bindings. Dependencies use the same roles. Mapped rename compares nested callable identities, reference roles and declaration ownership. The separate effect report retains the shared address-taken union rather than treating indirect calls as pure. Exact shapes, revisions and examples are in [FUNCTION_VALUES.md](FUNCTION_VALUES.md).

## Capture identity in package 0.18

Every model has required `closures`. Anonymous source declarations carry kind closure and display name `<closure>`; descriptors record creator/body/keyword and source-ordered capture IDs/types/spans/copy mode. Capture tokens and body reads retain original source IDs with distinct capture/capture_read roles. Checked edits compare mapped descriptors and nested callable types. Anonymous declaration rename is rejected; original bindings, parameters and enclosing generic types remain editable. See [CLOSURES.md](CLOSURES.md).

## Native callback contracts and observations in package 0.19

Closed descriptors add callable/return/list-of rules and callback argument indexes. Source callback arguments retain normal binding identity under role callback; indirect sites distinguish value_call and native_callback, both covered by the same target union. Execution/diagnostic envelopes optionally transport measured observations after execution starts. They remain source-derived data, never executable authority. Syntax/recovery also correct the unqualified function-reference nullable qualifier contract. See [NATIVE_LISTS_AND_METRICS.md](NATIVE_LISTS_AND_METRICS.md).

Package 0.20 inspection requires `analysis_budget` (limits and used identity/type work), narrows identifiers/rename names to 256 ASCII bytes and preserves host limits during checked edits. See [ANALYSIS_LIMITS.md](ANALYSIS_LIMITS.md) for the exact charging scope and migration.

Package 0.21 retains checked generic call/reference instantiations for lowering; they are Rust-readable seeds rather than added semantic wire fields. Their argument types participate in the analysis counter. See [TYPED_IR.md](TYPED_IR.md) for the new query and reference-only execution option.

Package 0.22 execution/diagnostics 0.14 optionally carry direct-evaluator frame observations (`vm.live_slot_limit`, `vm.peak_slots`); see [DIRECT_IR.md](DIRECT_IR.md). IR query and semantic/rename shapes are unchanged.

Package 0.25 adds `loop_binding` symbols with inferred element types, immutable bindings, a source-owned child scope and ordinary resolved read/capture/indirect-call references. For collections are resolved before introducing their body binding; existing no-shadowing rules apply. IR revision 0.2 carries `for` operations and iteration-slot cleanup. [ITERATION.md](ITERATION.md) specifies snapshot/evaluation/source-site behavior.
