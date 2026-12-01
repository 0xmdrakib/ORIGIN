# Experimental file modules and project snapshots 0.7

Available in ORIGIN package 0.21.0 (introduced in 0.3; collection signatures added in 0.4; nominal records added in 0.6; enums/match added in 0.7; bundled IO added in 0.9; canonical Result module/propagation added in 0.12). These reversible rules do not settle package identity, visibility, initialization, dynamic loading or the production execution backend. The full language goal remains active.

## Source rules

```origin
import "math.origin" as math;
import "number/prime.origin" as number;
print(math.gcd(1071, 462));
print(number.is_prime(997));
```

Imports are file-level declarations, may appear among other file-level declarations/statements, and are available throughout that file. An alias must be unique and cannot be a builtin name; functions, parameters and local bindings cannot reuse an import alias. Calls have exactly one optional qualifier: `alias.function(arguments)`. Whitespace/comments may surround the dot. A qualified name is not a first-class value. Nested qualification and reexports are unsupported.

All named functions, records and enums in a module are exported in this experiment. Unqualified calls resolve only to that module's own functions, record constructors or a closed intrinsic. Imports are explicit and non-transitive. Two modules may define the same function name independently. Aliases can point to the same normalized file; that file is parsed and checked once. Each module export interface is built once and shared across aliases; only used qualified calls/constructors materialize checker lookup entries. All reachable functions are checked, including uncalled functions and unused imported modules.

Only the designated entry may contain executable script statements. Other reachable files may contain imports, records, enums and functions only. Thus imports never run initialization code and cycles require no initialization order. Cyclic function imports and mutual recursion are allowed; the ordinary interpreter's shared execution/depth bounds still apply. When the entry is imported by a cycle, its script executes exactly once as the entry. Functions never capture script bindings in any module.

The source AST retains an import's raw decoded path, path-literal span, alias and full declaration span. A qualified call retains separate alias and member names/spans. Tokens continue to reconstruct exact source. The private linked AST qualifies function names and relocates ranges for the development interpreter; it never replaces the source AST or becomes an editable authority.

## Paths, snapshots and loading

`project::compile_project(entry, &sources)` is a pure in-memory API. `sources` maps normalized root-relative paths to exact UTF-8 text; `entry` must be normalized. Only the reachable import graph is captured and analyzed. Unreachable supplied files are ignored and absent from the resulting snapshot.

The reserved exact import `"std:io"` resolves to immutable bundled ORIGIN source, independent of the importing file. Other paths use forward slashes and ASCII letters/digits/underscore/hyphen/dot in components, ending in `.origin`. Imports resolve relative to the importing file; `.` is removed and `..` can move upward while remaining in the project root. Empty components, absolute/drive/backslash paths and root escapes are rejected. Resolved paths differing only by ASCII letter case are rejected for portable behavior. Identity is the normalized path, not inode identity or a package version. Nested directories are supported.

`project::load(entry_file)` reads the same graph from disk. The canonical entry file's parent is the root, so place a project entry in its root directory. Each normalized target is canonicalized and must remain under that root, including symlink/junction targets. Actual reads stop after 1 MiB plus one byte. Canonicalization/read checks are ordinary development-tool checks, not race-free OS isolation or a sandbox. Disk reads are not a universal atomic filesystem snapshot; analysis and previews are consistent with captured strings. The 0.26 experimental layer adds shared source locks, ancestor coordinator checks and pending-transaction refusal for cooperating readers; see [disk transactions](DISK_TRANSACTIONS.md) for its exact full-gate verification status and external-writer boundary.

The [manifest-based CLI](PROJECT_WORKFLOW.md) sets the root to the directory containing `origin.json`. Its entry can be in a subdirectory without changing the project boundary.

Bounds: 1 MiB per source, 4 MiB total reachable sources, 64 reachable modules and import-discovery recursion depth 32. Already discovered cycle/diamond targets do not increase discovery depth. These bounds do not guarantee total compiler memory or wall time. Invalid paths use E0501; absent/unreadable imported sources E0503; duplicate/reserved aliases E0504; imported script statements E0505; graph limits E0507. Parse/type/runtime errors retain their own code and the correct module path/local span. Single-file compilation rejects imports with E0500 and points to the project commands.

## CLI and examples

```powershell
cargo build --offline --locked
target/debug/origin.exe project-check examples/project/main.origin
target/debug/origin.exe project-run examples/project/main.origin --json
target/debug/origin.exe project-inspect examples/project/main.origin
python tools/project_demo.py
```

The example contains three actual files and outputs `3628800`, `21`, `true`. The demo renames GCD in its declaration and two cross-file call sites, compiles/runs the preview project, checks equal output and verifies the original project remains unchanged. This verifies that example, not arbitrary program equivalence.

`project-rename ENTRY REQUEST.json [--json]` emits a project preview. `--json` preserves the usual diagnostic/execution envelopes; inspection and rename previews always use JSON. Project diagnostics report normalized module paths (entry load errors can use the requested path). Rename/check/inspection do not write source files. With explicit create authority, project execution can create data files, including paths chosen by the program; grant selection must account for that. CLI rename request reads are capped at 32 MiB.

## Inspection and identities

`origin.project/0.16` contains `entry`, a path-sorted `modules` array, direct import `dependencies` and `analysis_budget`. Each module contains `id`, `path`, exact `source`, source-order resolved `imports`, source-position-sorted `module_references`, `source_kind`, `read_only`, and `semantic`. File modules use source kind `file`/false; bundled modules use `bundled_standard_library`/true, describing compiler ownership rather than disk permissions.

Resolved imports contain the alias Name, normalized target `path`, and import declaration `span`. Module references record the used alias, target module ID and alias-token span. Semantic call references cover the function-member token, allowing a function rename to leave qualifiers/comments untouched. Qualified constructors and type annotations also record alias-token module references. An import dependency is recorded even if no expression uses it. Semantic read/write/call/type/construct/initialize/pattern edges remain in each module's semantic records; inspection is not transitive effect or whole-program impact analysis.

Project semantic records use **`origin.project-semantic/0.15`**, distinct from the standalone `origin.semantic/0.18`. They have the same fields, with different identity/target rules: local declaration IDs are `<path>#s<byte>`, blocks `<path>#b<byte>`, and other local scopes/owners `<path>#module`/`<path>#script`. `prelude` and `builtin:<name>` remain shared synthetic identities. Each module includes the eleven public closed builtin declarations. The bundled IO module additionally contains its two private host declarations; the bundled FS module contains compiler-owned private declarations for its wrappers; std:list contains its three private list operations. Every non-builtin reference target is a declaration in some reachable module; it need not occur in the referring module's symbols array. Ranges are always local to the containing module's source. Offsets/IDs remain snapshot-local and change when text moves.

Ordering within each semantic model follows the standalone conventions. Inspect every module when resolving targets or finding direct cross-file callers/readers. There is no dedicated query server, incremental cache or persistent identity scheme yet. Formal envelopes are in [project.schema.json](schemas/project.schema.json), [project-rename.schema.json](schemas/project-rename.schema.json) and [project-rename-preview.schema.json](schemas/project-rename-preview.schema.json). Current syntax is 0.14, standalone semantic/inspection/rename 0.16 and project families 0.13; diagnostics/execution are 0.13. See [COLLECTIONS.md](COLLECTIONS.md) for recursive type/contract shapes.

## Project rename preparation

```json
{
  "schema_version": "origin.project-rename/0.15",
  "expected_sources": {
    "main.origin": "import \"lib.origin\" as lib; print(lib.f());",
    "lib.origin": "fn f() -> Int { return 42; }"
  },
  "symbol_id": "lib.origin#s3",
  "new_name": "answer"
}
```

Unknown request fields, unsupported versions, invalid/reserved names, builtins, absent symbols and any exact-source mismatch are rejected. The expected map must contain every reachable source and no extra files. A dependency changed since inspection invalidates the entire request, even if the selected declaration's file is unchanged. Import aliases are separate module metadata and are not rename targets in this experiment.

The compiler collects the resolved declaration and all known read/write/call/type/construct/initialize/pattern reference spans across the captured graph. It preflights each resulting source and total project size before duplicating replacement text, assembles disjoint edits in source order into private strings, reparses/rechecks the full reachable graph, maps every old declaration through the edits, verifies declaration kinds/mapped nominal types/mutability/signatures/record/enum membership, and compares each reference's mapped target and role. A rename cannot be accepted merely because a captured name remains type-correct. Unrelated same-spelled declarations, strings and comments are untouched.

Only complete validation returns `origin.project-rename-preview/0.15` with `symbol_id`, `base_sources`, `new_sources`, path/position-sorted `edits`, and the declared validation steps. Same-name requests are valid no-ops. Preview does not mutate the original snapshot or disk and has no partial-success result. The separate 0.26 [disk apply/recovery layer](DISK_TRANSACTIONS.md) recomputes this checked rename, compares exact locked disk inputs and requires an inspected recovery request after interruption; its exact full-gate report establishes verification status. Coordinated editor-buffer merging, cancellation and arbitrary behavioral-equivalence proofs remain separate requirements.

Record headers are collected across the complete graph before field/function signatures are resolved; forward and cyclic type references retain finite canonical declaration identities. `alias.Record` works in annotations and `alias.Record(field: value)` constructs values. Multiple aliases preserve identity. Fields are owned by the defining record and can be renamed across constructors and mixed read/write paths. See [RECORDS.md](RECORDS.md).

Enum types and variant construction/patterns use `alias.Type` and `alias.Type::Variant`. Each qualifier contributes a module reference and each variant/payload label resolves to its owning declaration across the graph. Shared aliases/self-imports preserve nominal identity; recursive record/enum payload signatures remain finite. See [ENUMS_AND_ERRORS.md](ENUMS_AND_ERRORS.md).

## Editor overlays in package 0.8

`load_with_overlays(root, entry, overlays)` shares the bounded reachable-module loader with the CLI. Exact editor text overrides disk for owned paths; new unsaved modules can be supplied. Canonical containment is checked while lexical module paths remain identities. The LSP adapter rebuilds checked graphs from current overlays and closed-file disk reads. This does not add package identity, persistent IDs, atomic filesystem snapshots or a sandbox. See [EDITOR.md](EDITOR.md).

## Bundled sources in package 0.9

`std:io` counts toward source/module/import-depth limits and participates in exact snapshots, references, nominal identity and rename validation. It cannot be an entry. Supplied source/overlay maps may include identical bundled text for snapshot validation, but cannot override it (E0508). Rename of bundled declarations is rejected (E0403); user renames leave the bundle exact. Preview source maps retain the bundle, so clients must skip its key when writing copied files. LSP uses a read-only virtual URI; see [IO.md](IO.md) and [EDITOR.md](EDITOR.md).

Package 0.10 adds a separate `project-effects` query over this same checked graph. It propagates three supported host effects through resolved function calls while distinguishing unused functions from entry reachability; project inspection itself retains its existing wire shape. See [EFFECTS.md](EFFECTS.md).

Package 0.11 adds source-owned generic records/enums/functions, scoped parameter navigation and checked edits under these existing rules; see [GENERICS.md](GENERICS.md).

Package 0.12 adds compiler-owned `std:result`, postfix propagation, bare-result acknowledgement and typed operator tooling; current revisions and exact rules are in [ERROR_PROPAGATION.md](ERROR_PROPAGATION.md). Legacy IO enums and their authority/physical-effect semantics remain compatible.

Package 0.13 adds compiler-owned `std:fs`, opaque type imports and entry-only root acquisition. All three bundled modules participate in exact reachable snapshots, immutable-source checks, nominal identity and mapped rename validation. FS resolves as `std:fs` with read-only URI `origin-stdlib:/fs.origin`; root functions cannot be acquired inside user helpers. [AUTHORITY.md](AUTHORITY.md) defines launch policy and current wire revisions.

Package 0.14 changes only the scoped host backend to native directory-relative operations; source/module/semantic versions remain at their 0.13 revisions. Diagnostic/execution reports advance to 0.10 and expose the backend boundary. See [NATIVE_FILESYSTEM.md](NATIVE_FILESYSTEM.md).

Package 0.15 extends immutable std:fs source with read-resource types and scoped streaming APIs. Project lifetime metadata is qualified alongside references/owners; checked rename preserves exact scope protocols and all bundled source. See [RESOURCES.md](RESOURCES.md).

Package 0.16 extends immutable std:fs with writer resource/open/error protocols and owner-only finalization. Exact project snapshots and mapped edits retain both resource protocols and standard flags. See [WRITERS.md](WRITERS.md).

Package 0.17 bundles immutable `std:list` at `origin-stdlib:/list.origin` and resolves qualified function-value references through existing aliases. The lowering pass leaves indirect local/parameter callees unqualified. Function references and callback parameter types participate in checked project rename; see [FUNCTION_VALUES.md](FUNCTION_VALUES.md).

Package 0.18 qualifies anonymous closure/capture/creator IDs while keeping source-local ranges. Linked immutable bodies relocate keyword/capture/parameter/type/body spans, and indirect local callees remain local. Returned/generic closure factories execute across files and checked rename preserves their capture contracts. See [CLOSURES.md](CLOSURES.md).

Package 0.19 retains public generic std:list signatures while restricting three native callback operations to their compiler-owned module. Callback descriptors/source roles and native-dispatch effect sites are versioned; Rust/project CLI measured execution maps failures to the original module and retains counters. See [NATIVE_LISTS_AND_METRICS.md](NATIVE_LISTS_AND_METRICS.md).

Package 0.20 enforces normalized path/component/depth bounds, rejects reserved portable device stems, shares a token/analysis budget across the reachable graph and reports that budget in inspection 0.14. See [ANALYSIS_LIMITS.md](ANALYSIS_LIMITS.md).
