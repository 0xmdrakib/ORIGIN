# ORIGIN project tests

ORIGIN 0.24 supplies a source-based project test workflow. Each `*.test.origin` file is an ordinary checked script and a separate test case. Use functions/imports for reusable setup and `assert` for expectations. A successful script passes; syntax, type, import, lowering, assertion, arithmetic, fuel, depth or other runtime failures fail the case.

```powershell
origin test examples/testing
origin test examples/testing --metrics --json
origin test examples/testing --ir-vm --metrics --json
origin test examples/testing --ir-reference --fail-fast --json
```

The command's root is the module root for every selected case. `nested/collections.test.origin` can import `../math.origin` inside that root. Existing module rules still apply, including explicit aliases, sealed standard modules, portable names and no top-level script statements in imported modules. Test files use the canonical `.origin` extension with a `.test` stem suffix. This workflow introduces no source test annotations or permanent package visibility/initialization rule.

From a project directory, `origin test` selects the nearest [project manifest](PROJECT_WORKFLOW.md) and skips nested directories with their own `origin.json`. Supplying `origin test ROOT` keeps explicit-root discovery.

## Discovery and frozen inputs

Discovery traverses an existing directory iteratively, then sorts test IDs by their normalized relative path. Hidden directories and directories named `target`, `artifacts` and `node_modules` are excluded. Symlink/reparse entries in the considered tree are rejected, including directory junctions; regular test files are required. Test IDs must satisfy the portable module path rules and cannot differ only in letter case. Traversal has finite path/component/entry/case limits.

Before any test executes, preparation compiles each discovered graph using a shared source cache. Every first-read source and source-read failure is retained. Later tests use those exact inputs without reopening source files. A test that creates another test's missing import does not make that import available in the current run. Compilation is repeated from the frozen cache when executing a case, keeping live compiler metadata bounded to one project at a time. The snapshot records first observations per path; it does not claim one atomic filesystem-wide read instant. Canonical source containment uses the existing loader model and is not race-free OS isolation.

The snapshot contains exact source text and the compiler's four sealed standard modules, together with normalized cached input errors. Global case aliases for source paths are rejected. The snapshot and compiler version allow a human or agent to identify the actual code tested, even after files change. A source/snapshot/discovery admission failure prevents all test execution. Finding no tests is `E0813`, rather than a successful zero-case result.

## Isolation, grants and execution

The default engine is the AST runner. `--ir-vm` and `--ir-reference` select the existing development runners and are mutually exclusive. Compiled native programs continue to use the separate native build workflow; this command does not invoke Cargo or silently compile binaries.

Every executing case receives a fresh host session with independent authority issuers, revocation state, operation/byte budgets, counters and resource tables. Configured directory handles are pinned once and shared into fresh sessions. Foreign-session authority is rejected. Using-owned resources close on all existing supported exits; one failed case does not leave its runtime resources live for the next case. This host-session isolation is synchronous execution, without source-level parallel tests.

IO is denied by default. `--explicit-io`, `--allow-read ROOT` and `--allow-create ROOT` retain their existing meanings. The caller explicitly chooses grant roots. File contents and committed creations in those roots remain shared filesystem state across cases; fresh authority does not undo writes or create per-case fixture directories. Use separate fixture paths where a test needs independent files. Invalid grant configuration fails before any case executes.

`--fail-fast` stops execution after the first failure; preparation still freezes all selected graphs first. Remaining cases are explicitly skipped. Without it, compilation and runtime failures are collected and subsequent cases execute. The command exits 0 only when every discovered case passes, 1 for failures, skipped/capacity-stopped runs or setup errors, and 2 for invalid command options.

## Bounds and reporting

| Admission | Default maximum |
| --- | --- |
| Examined directory entries | 4,096 |
| Test cases | 128 |
| Frozen source/error paths, including standard modules | 512 |
| Retained UTF-8 source bytes across the suite | 16 MiB |
| Retained compact executed-case JSON trace bytes | 32 MiB |
| Trace capacity reserved before each execution | 16 MiB |
| Diagnostic message/help preview | 4,096 UTF-8 bytes each |

Trusted Rust hosts can lower suite limits, without raising the defaults. Ordinary per-file/project/type/IR/runtime/IO limits continue to apply. The per-case trace reservation covers the existing output/IO limits and bounded diagnostics. Actual compact JSON size is counted through a non-retaining writer. If the remaining trace budget cannot admit another execution, remaining cases are skipped with `trace_capacity`; the suite reports `stopped` and exits unsuccessfully. Structural case IDs/skipped summaries and source snapshots have their own finite bounds. These are logical/serialized capacity controls, rather than exact allocator or CPU limits.

Package 0.29 advances the report from 0.1 to 0.2 because its shared execution/IO schema dependency advances to 0.17. The test command itself has no virtual-configuration adapter; native grants and test behavior remain as documented. Old archived reports keep their 0.1 contract.

Human output shows PASS/FAIL/SKIP, source diagnostics and a summary. `--json` returns `origin.tests/0.2` with:

- Compiler version, engine, fail-fast setting, limits, used capacities and passed/failed/skipped counts.
- Exact frozen `sources` and cached `input_errors`, with relative file identities and sealed `std:` identities.
- Ordered case outcomes; failure phase, byte span, line/column and bounded diagnostic previews with original byte counts and explicit truncation flags.
- Runtime output on successful cases, full IO/resource ledgers on executed cases, optional `--metrics`, and direct-IR frame observations when that engine executes.

Failures before runtime omit runtime observations. Discovery/admission/configuration errors use the ordinary diagnostics contract. Test reports are query results and cannot be promoted directly into checked executable programs.

## Evidence

`tests/testing.rs` exercises nested root-relative imports, three-engine equivalence, frozen changed/missing sources, compile/trap/fuel failures, fail-fast/trace stops, exact source capacity, case aliases, excluded directories and fresh resource/authority counters. Compiler unit tests cover foreign-authority rejection and disclosed UTF-8 previews. `tools/testing_demo.py` independently consumes the CLI, creates a missing source from a running test and compares exact output/errors/metrics/file bytes/resource ledgers across engines.

The managed Windows host denies junction creation through both `mklink /J` and PowerShell. The new junction/escape integration test is explicitly ignored for that permission requirement; no passing local junction-discovery claim is made. The Unix link/literal-backslash case is conditional and needs Unix execution. Existing native-filesystem tests retain their own evidence. The current immutable verification report/source archive identifies actual executed tests and ignored cases.

[ADR 0025](DECISIONS/0025-source-test-workflow.md) records the reversible choice. Package resolution/visibility, source-level test declarations, fuzz/property generators, debugger integration, parallel execution, filesystem/process isolation, native test orchestration and cross-platform acceptance remain attached to the full execution plan.
