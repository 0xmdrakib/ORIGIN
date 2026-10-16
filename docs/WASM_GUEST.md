# Provisional compiled Wasm guest

Package 0.30 integrates a Rust AOT mapping of the complete current checked IR into `wasm32-unknown-unknown`, using the shared value, arithmetic, logical-cost, authority and resource kernel. Generated code contains static functions and control flow; it does not load a serialized AST/IR interpreter. This is an experimental target under packages 13/14/18 of the [twenty-package plan](EXECUTION_PLAN.md), not a permanent backend, memory model, foreign ABI or UI syntax. [ADR 0031](DECISIONS/0031-wasm-one-shot-guest.md) records the alternatives.

Current status is 0.30 integration in development. Actual Node smoke returned `42`; six separately retained browser clock preflight attempts exercised ordinary and exact high clocks plus rejected clocks. The full current corpus, independent audit and final engineering gate must establish evidence for their exact source archive. Those preliminary observations do not verify later edits. [PROGRESS.md](PROGRESS.md) records finalized historical evidence and current status.

## Checked program and virtual authority

`origin project-wasm ENTRY.origin --json` emits `origin.wasm/0.1`: target, runtime ABI `origin.native-runtime/2`, provisional host ABI `origin.wasm-host/1`, test-hook classification, generated Rust and decimal-string limits. Only checked source selects the program. A host request is strictly bounded `origin.virtual-io/0.1` data, with explicit required nullable read/create roots, virtual directories, raw lowercase hex seeds and lowerable budgets. It cannot replace code or deserialize credentials. [VIRTUAL_IO.md](VIRTUAL_IO.md) specifies paths, admission and the shared IO/resource behavior.

The request is at most 18 MiB; seeds are at most 64 directories plus 64 files, 1 MiB per seed and 8 MiB raw seed bytes total. The shared volume remains at most 1,024 entries and 8 MiB actual raw bytes; the seed cap does not redefine the final snapshot's per-file bound. All host filesystem/network/DOM access is absent from the guest import surface. Finish means memory-only completion. Native source artifacts and ABI2 signatures remain unchanged.

## One-shot mailbox

The linked binary exports exactly six functions, one memory and the immutable i32 metadata globals `__data_end` and `__heap_base`:

| Export | Core Wasm type | Meaning |
| --- | --- | --- |
| `origin_wasm_abi` | `() -> i32` | Returns 1 |
| `origin_wasm_request_begin` | `(i32) -> i32` | Admit one zero-initialized request allocation; 0 accepted, 3 rejected |
| `origin_wasm_request_ptr` | `() -> i32` | Guest-owned input address during Input, otherwise 0 |
| `origin_wasm_run` | `() -> i32` | Execute once; 0 success, 1 language error, 2 configuration rejection, 3 transport failure |
| `origin_wasm_response_ptr` | `() -> i32` | Owned completed response address, otherwise 0 |
| `origin_wasm_response_len` | `() -> i32` | Owned completed response length, otherwise 0 |

Fresh → Input → Running → Done admits one run. There is no free/reset API, caller-supplied pointer or executable request. Over-cap/allocation-failed admission keeps Fresh, returns 3 and creates no DTO. Wrong-state calls return3 or0 as appropriate without allocating or replacing accepted input/completed output. Accepted malformed configuration consumes the attempt and produces status 2 with no execution payload. Response allocation/capacity failure uses a static status 3 DTO disclosing that effects may have occurred and final observation is unavailable. Mailbox borrows/locks do not remain live through imported calls.

The adapter interprets exported i32 pointers as unsigned addresses, validates ranges against a fresh memory buffer after growth, copies the complete bounded response and validates UTF-8, closed shapes and exact integer encodings. Production imports exactly `origin_host.monotonic_ns: () -> i64`; instrumented artifacts additionally import `origin_test.checkpoint: () -> ()`. Tables are private; there is no start function, imported memory/table/global, WASI, shared memory or memory64. The instrumented checkpoint is a test facility, never a production hook.

## Integer and result contracts

The separate `origin.wasm-result/0.1` DTO has `{schema_version,host_abi,runtime_abi,integer_encoding,status,source_schema_version,result,frames,error}`. Every integer observation is a canonical decimal string, including counters, spans, frames and signed system-error codes. Booleans/null/Text remain their own types; numeric-looking user output is never coerced. Noncanonical zeros/signs/exponents, JSON numbers, duplicate fields, invalid Unicode and malformed nested data are rejected.

Success carries `result:{output,io,virtual_io,metrics}` and `source_schema_version:origin.execution/0.17`; language failure carries `{path,diagnostics,io,virtual_io,metrics}` and diagnostics 0.17 lineage. Frames contain `live_slot_limit` and `peak_slots`. These string-encoded payloads are not labelled as ordinary execution/diagnostics documents. Configuration/transport errors have null lineage/result/frames and exact error kinds `configuration`/`response_capacity`. The normal language-failure result retains actual acknowledged bytes and cleanup events. Response capacity is 64 MiB, independent of the tighter output, volume and ledger limits.

Node provides `process.hrtime.bigint()`. Browser Workers convert a small relative `performance.now()` value into BigInt nanosecond units; this conversion does not imply nanosecond clock resolution. Both adapters require a nondecreasing u64 BigInt and pass its i64 bit pattern exactly. Tests include `2^53+1` and `2^63+1`; Number, negative, overflow, backwards, throwing and reentrant clocks fail explicitly. Browser clock behavior follows [High Resolution Time](https://www.w3.org/TR/hr-time-3/) and the [Wasm JavaScript i64/BigInt mapping](https://www.w3.org/TR/wasm-js-api-2/).

## Memory, traps and Worker ownership

The linker places a 16 MiB stack first, sizes initial memory from linked data/heap requirements and sets a 512 MiB maximum. Both Cargo profiles use panic abort. The binary inventory checks real memory limits, stack pointer, static-data ranges, metadata globals and exact import/export types; a label alone is insufficient. These flags follow [LLD's WebAssembly interface](https://lld.llvm.org/WebAssembly.html). They bound linear memory, not all browser/engine/process memory or host allocation overhead.

Each attempt owns a disposable instance, memory, VFS and Worker. The parent owns its generation/identity, deadline and terminal outcome. Cancellation/termination invalidates the run and discards late messages; a discarded Worker cannot publish a new final result. A language diagnostic is a normal observed result, while a hard trap, allocation failure, invalid import/clock or terminated Worker can make the final IO/resource snapshot unavailable. Never invent a zero ledger, claim guest destructors ran or infer external durability. Even retained forensic response bytes do not override an unavailable supervisor outcome. A completed response and a later Worker-shutdown problem are separately represented.

Adversarial binary probes are explicitly classified separately from compiler-built programs. Fixed recipes replace only the run body or clock-import name of a genuinely built guest. One probe reaches the 512 MiB ceiling, observes failed growth beyond it, calls the clock and traps; this is evidence about that probe, not a proof of every allocator OOM path. Instrumented compiled programs test real interruption after an acknowledged prefix and before writer finish. The normal instrumented completion is also compared with the same native oracle.

## Reproduction and independent evidence

Prerequisites are Python 3.11+, Node, Rust/Cargo, the installed `wasm32-unknown-unknown` target and cached locked dependencies. Build one guest with:

```powershell
python -X utf8 tools/build_wasm.py experiments/wasm/smoke.origin --out artifacts/wasm-builds/smoke/debug
python -X utf8 tools/wasm_demo.py
python -X utf8 tools/audit_wasm.py
```

The conformance client defines 35 current value/IO/core cases in debug and release Wasm, with a shared explicitly declared debug-native oracle per program, plus 26 configuration, clock, state, timeout, checkpoint and binary-probe cases. It retains exact raw responses, source/lock/compiler/runtime/sysroot/tool hashes, generated Rust/Cargo inputs, offline lock preparation, locked build logs, Node observations and IR coverage. The union of actual compiled corpus graphs must contain all 28 current operations and 27 intrinsics. Native-debug comparison verifies the declared semantic/frame policy; it is not native-release parity or a performance comparison. Engine instruction validation is separate from structural inspection.

`audit_wasm.py` independently reads bounded files, reconstructs probe mutations, recomputes binary structure/hashes, checks complete source/tool/lock relationships, exact output/error oracles, snapshots and nonelapsed native equivalence. It imports neither producer nor JS adapter and never executes recorded commands. Public compiler samples live under `wasm-demo/contracts/`; private provenance and Worker observations have separate report versions. `ORIGIN_ARTIFACT_DIR` selects the retained root. Hashes bind local bytes and consistency, not signed attestations against fabricated history.

After actual browser execution of a retained manifest:

```powershell
python -X utf8 tools/browser_wasm.py artifacts/wasm-demo/browser-cases.json --out artifacts/wasm-browser
python -X utf8 tools/audit_wasm.py --browser-report artifacts/wasm-browser/observations.json
```

The server prints a fresh confined loopback URL; a real browser's Run all cases button executes it. It never compiles uploaded source or grants guest OS IO. Nonce/origin-bound bounded evidence capture retains complete responses. The optional independent browser audit joins built Wasm/request hashes to the native oracle and checks the companion `browser-control.json`, actual DOM and screenshot hashes. Browser binary identity/launch flags remain explicitly unavailable when the browser tool cannot expose them. Recorded CSP violations remain evidence even when their origin is undetermined; zero violations are not assumed. The strict CSP permits same-origin modules/Workers and `wasm-unsafe-eval`, following [CSP3](https://www.w3.org/TR/CSP3/).

The first workbench previews source output via textContent with a disclosed16 KiB display cap; complete raw bytes remain separate. Fake-Worker race/disposal tests do not establish real browser keyboard, hostile-markup, cancellation or stale-result interactions. Such claims require actual retained interaction evidence.

## Retained next frontend requirement

Finalized 0.31 exercised ordinary typed State/Event/View through a bounded DOM/event inventory adapter, with its own exact gate and actual browser/focus evidence. Current [0.32 composition](COMPONENT_COMPOSITION.md) adds ordinary inventory/detail modules and atomic two-pane host rendering. Permanent syntax/reactivity/ownership/rendering/hydration remains open. The full [frontend vision](FRONTEND_VISION.md), services, systems/FFI, concurrency, numerical/AI/GPU, tooling and all twenty packages retain measured speed/security and human/agent authoring acceptance.
