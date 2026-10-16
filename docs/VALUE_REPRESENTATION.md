# Private boxed nominal payload experiment

Status: historical experimental 0.28 integration, verified by finalized run-r2jxk3wt and independent postverification. Fresh layout/conformance/paired evidence includes OS release, machine and CPU provenance, separately from the earlier sealed preflight. Changed 0.29 virtual-host/portability source needs its own evidence. [ADR 0029](DECISIONS/0029-boxed-value-payloads.md) records alternatives; the full twenty-package goal and full-IR Wasm/browser requirement remain unchanged.

## Representation and purpose

The shared runtime keeps an internal tagged `Value`. A scalar List stores an eager `Vec<Value>`; frame slots store `Option<Value>`. An inline tagged cell must accommodate its largest payload, so nominal data can affect scalar-list/frame storage even in programs which create no records or enums.

Package 0.28 moves the private Record and Enum payloads behind `Box`:

```text
Value::Record(Box<RecordValue>)
Value::Enum(Box<EnumValue>)
```

Record payloads retain their type identity, named fields and cached logical weight; enum payloads additionally retain the variant name. Lists remain eager `Vec<Value>`. Text, function/capture handling, capability tokens and resource identity retain their existing behavior. This changes private payload placement rather than adding packed Int lists, copy-on-write, interning or a new source value category.

`Box` cloning clones the owned payload and its fields; it does not delegate shared mutable ownership. Derived equality compares contents. List copies remain independent eager value copies, and mutations of a copied nested record/enum must not affect the original. Existing immutable closure environment sharing and sealed capability delegation keep their separately documented semantics; this experiment does not redefine them as deep-copied authority.

## Observed layout and evidence boundary

On Windows x86-64 MSVC with Rust/Cargo 1.94.1, the historical 0.27 probe and current 0.28 release probe observed:

| Public trusted wrapper / token | 0.27 size | 0.28 size | Alignment |
| --- | --- | --- | --- |
| `native_runtime::Val` | 80 bytes | 40 bytes | 8 bytes in both probes |
| `Option<native_runtime::Val>` | 80 bytes | 40 bytes | 8 bytes in both probes |
| `host_io::Capability` | 32 bytes | 32 bytes | Not asserted here |

Four targeted private tests and eight integration tests passed in preflight. Debug observations also found private Value/native Val/Option cells at 40 bytes aligned to 8, with boxed payload sizes Record 56 bytes and Enum 80 bytes. The inline wrapper width is therefore measured at half the historical width on this host. Separate paired workload observations below show lower flat-copy resident/commit medians and mixed timing; they do not establish a general speed/memory improvement. These observations are neither portable Rust layout guarantees nor a stable foreign ABI, and preflight is not the full gate.

Logical value weight remains the existing source policy. For example, a flat Int List charges 32 units per element plus its container weight; that counter is not the observed 80-byte historical cell stride, allocator usage or resident memory. Boxing must not silently lower source work charges, raise admission limits or move the first error. Physical representation and source cost accounting remain distinct.

## Preserved behavior and tradeoff

The shared AST/direct IR/native kernel must preserve:

- Exact output, nominal type/variant labels, equality and independent nested copy/update behavior.
- Checked arithmetic/indexing, left-to-right evaluation and source-local diagnostic code/span/help.
- Existing fuel, logical value work, depth, output, aggregate weight and frame-slot bounds, including failure order.
- Generic bodies, callback/capture snapshots, List/Text iteration and Result propagation.
- Capability issuer/revocation identity, resource borrow/escape rules, owner-only finish and all-exit cleanup/primary-error preservation.

Every constructed/copied Record or Enum now needs a separate owned payload allocation and later dereference. Empty enum variants and record/enum-heavy tasks can regress even if scalar List cells become smaller. Heap pressure, locality and allocation failure behavior remain concerns; this experiment does not claim a physical-memory bound or a universally better representation. The nominal-heavy corpus must be retained alongside scalar cases so a favorable list observation cannot hide that cost.

## Compared alternatives

| Candidate | Potential benefit | Additional boundary |
| --- | --- | --- |
| Box private Record/Enum payloads | Reduces large inline nominal payload pressure while retaining one tagged List/value path and eager copies | Extra allocation/dereference for nominal data; actual layout and workload results required |
| Packed Int List storage | Directly reduces scalar element storage/copy work | Construction/empty/index/update/iteration/callback conversions need additional representation paths and complete semantic/cost tests |
| Copy-on-write storage | Can avoid physical copies until mutation | Alias separation, nested writes, resource restrictions, failure order and unchanged logical charges need explicit comparison |
| Intern nominal/field names or metadata | Can reduce repeated identity/name allocations | Pool ownership/lifetimes, finite capacity, lookup costs and cross-module identity must remain correct |
| Keep inline payloads | Avoids a payload allocation for nominal values and retains the existing baseline | Every cell pays the largest inline representation's storage cost |

The selected first experiment is the private boxing change, because it tests the cell-size hypothesis with fewer execution paths. The alternatives remain open; the result does not choose ORIGIN's permanent memory or backend architecture.

## Required validation and measurements

After building the current debug/release ORIGIN binaries and installing the locked cached prerequisites described in [QUALITY.md](QUALITY.md), reproduce the current layout/conformance evidence first:

```powershell
python -X utf8 tools/runtime_layout.py
python -X utf8 tools/value_representation_demo.py
```

The layout tool retains `runtime-layout/report.json` with revision `origin.runtime-layout/1`, exact target/tool commands and source/library/probe hashes. The conformance client is configured for 20 native builds and 120 current queries, comparing AST/reference/VM/native behavior with retained fixtures, exact nonelapsed metrics/diagnostics and physical IO/resource checks. Its native receipts and source/query artifacts belong to the configured artifact root. The commands provide reproduction paths; their complete results remain established by their actual reports/logs.

Historical paired measurements are optional and require an explicitly trusted, locally retained verified 0.27 baseline manifest. Run them only after current layout and conformance artifacts exist:

```powershell
python -X utf8 tools/compare_value_representation.py --baseline-manifest artifacts/baselines/origin-0.27/run-5rxm2qda/manifest.json
python -X utf8 tools/audit_value_representation.py
```

The comparison verifies/extracts the archived baseline and builds old native programs against that old runtime. It requires identical generated Rust source and strict nonelapsed query equality between six old/current AST/VM/native paths. Six retained workloads, two warmups and nine serial samples yield 396 timed warmup/sample child runs, in addition to correctness queries and builds. `measurements/value-representation.json` retains the paired report. The auditor defaults to that report under the configured artifact root and independently checks retained evidence. The sealed preflight run passed both tools; its exact source binding and limited observations are recorded below.

The default full gate remains usable on a fresh checkout without historical artifacts:

```powershell
python -X utf8 tools/verify.py
```

To include the explicitly supplied baseline comparison and independent audit:

```powershell
python -X utf8 tools/verify.py --value-baseline artifacts/baselines/origin-0.27/run-5rxm2qda/manifest.json
```

The historical 0.28 plan had 39 default stages and 41 with historical comparison. Current tools/verify.py determines later integration plans. Exact final reports determine which stages ran, current test/client counts, ignored/skipped cases and pass/fail status; the planned totals are not completed verification evidence.

The root-owned exact layout probe must retain toolchain/target, commands and source/library hashes for historical/current observations. Historical executable comparisons must use the retained 0.27 executable/runtime receipt and current newly built artifacts, with exact matching program inputs/results. Rebuilding old generated source against the current runtime would not measure the historical representation.

The current corpus must cover scalar and nominal-heavy programs: empty/payload enums, nested generic records/enums/Lists, equality, copied mutations through fields/indexes, closure captures, callback return values, Result success/error propagation and resource exits. Compare AST/direct IR/reference/native results and logical diagnostics/metrics, with real IO/resource outcomes where applicable. Actual native builds must use the new runtime consistently; private representation changes cannot be validated only through the AST runner.

Performance evidence uses the disclosed [process methodology](PERFORMANCE_SUITE.md): two warmups, serial repeated samples, uncontrolled caches, exact outputs, commands, hashes and resident/commit provenance. Keep raw observations and nominal regressions visible. A layout reduction alone is not a speedup; a favorable short-process sample is not steady-state throughput or a general memory improvement. Current executed stage/test/client counts and final status come from the finalized report.

## Finalized 0.28 source-bound evidence

Run `run-r2jxk3wt` passed 41 stages and independent postverification. The 314-file archive SHA-256 is `519154bde23ebade611ad2769faf7929e3491e407e3fc891f6847fdb554b7f54`; `artifacts/verification/run-r2jxk3wt/report.json`, its `postverification.json` and `artifacts/baselines/origin-0.28/run-r2jxk3wt/manifest.json` identify the producing source/executables. Fresh paired evidence is under that run's `samples/measurements/value-representation.json`. Genuine old-runtime native builds, exact nonelapsed behavior and matched same-engine frames passed.

Fresh native flat-copy median working set was 9,367,552 to 6,742,016 bytes, and commit 5,988,352 to 3,358,720 bytes. Wall medians were 9.2172 to 8.3092 ms, with MAD 0.4986/0.6982 ms. These observations include parent overhead and uncontrolled caches.

| Native case | Baseline median wall ms | 0.28 median wall ms |
| --- | --- | --- |
| Flat copy | 9.2172 | 8.3092 |
| Record loop | 6.7137 | 6.9187 |
| Enum loop | 7.0458 | 6.6047 |
| Result loop | 7.0034 | 7.3187 |
| Empty record loop | 7.3844 | 6.9817 |
| Empty enum loop | 24.1495 | 25.9807 |

Timing remains mixed; these short-process observations prove neither significance nor general speed/memory superiority. They are distinct from the preflight numbers below and verify the archived 0.28 implementation only.

Later 0.29 comparison tools explicitly check baseline0.27/current0.28 execution0.16 or current0.29 execution0.17 before removing the version label for comparison of unchanged pure-workload fields. Raw retained queries are never rewritten or silently interpreted as another contract. All outputs/IO/logical counters and same-engine frame requirements remain strict.

## Sealed paired preflight evidence

The comparison and independent audit terminal-passed on Windows/Rust 1.94.1: six cases, six old/current paths, 396 timed warmup/sample children, 36 raw queries and 12 native build receipts. Old native programs genuinely built against the extracted historical runtime. Generated Rust source was identical; normalized nonelapsed outputs, IO and logical counters matched, with same-engine frame observations also matched.

`artifacts/value-representation-comparison/preflight-binding.json` binds these observations to the 314-file preflight `source.zip`, SHA-256 `a0dfcc9feecefdca0f151d76ab55cda29455504be1948b9086387520917e1517`. The comparison report SHA-256 is `a7a3ff4a21c48d4f360f372042649549e271749bd318849bea1e87e0fd9e6870`. This seal preserves the source which produced the numbers before subsequent documentation/provenance edits; it is not final current-source gate evidence.

For the native flat-copy case, median peak working set was 8.9296875 → 6.4296875 MiB, about 28% lower in this observation. Median peak commit was 5.69921875 → 3.1953125 MiB. Median parent-observed wall time was 8.5611 → 7.7828 ms, with median absolute deviation 0.1483/0.3911 ms. Resident/commit are different OS counters, and this process interval includes observer overhead with uncontrolled caches.

| Native case | Historical median wall ms | Current median wall ms |
| --- | --- | --- |
| Flat copy | 8.5611 | 7.7828 |
| Record loop | 6.7772 | 6.8906 |
| Enum loop | 7.6656 | 6.8559 |
| Result loop | 7.1155 | 7.4958 |
| Empty record loop | 7.7735 | 8.1910 |
| Empty enum loop | 6.7889 | 6.5373 |

The timing direction is mixed: record, Result and empty-record medians increased. These short-process observations do not establish statistical significance, a general speedup or a universal ranking, nor do they isolate allocation cost as the cause of any timing difference. The raw report retains all paths, samples and variance. Extra nominal allocation/dereference remains a tradeoff even with the measured flat-copy footprint reduction. The later finalized 0.28 gate regenerated layout/conformance/comparison/audit evidence with OS release/machine/CPU provenance, recorded separately above. The preflight seal remains evidence for its own earlier source.

## Compatibility and next work

Source syntax, semantic/IR/execution schemas, IDs, logical costs and public native runtime function signatures are unchanged by this private representation experiment. The native source contract/runtime ABI revision remains the existing trusted compiled-source bridge; it never promised a stable binary layout. Generated Rust and its runtime must be built together from recorded matching sources.

This is reversible runtime engineering under founding section 26. Permanent memory management, ownership, authoritative semantics, backend/layout/FFI and frontend models still require compared evidence and owner decisions. Portable capability/runtime separation and full-current-IR Wasm/browser mapping remain the next target requirement; boxing neither implements Wasm nor resolves native dependency/thread/clock boundaries. Systems, services, concurrency, numerical/AI/GPU, richer abstractions, tooling and adoption retain their full acceptance gates.
