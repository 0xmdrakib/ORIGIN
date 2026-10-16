# Ordinary typed component guest experiment

Status: package 0.31 ordinary typed component bridge finalized in `run-2wruz1ts`, with 51 engineering stages and independent actual application/browser/focus audits. [PROGRESS.md](PROGRESS.md) binds exact source/archive/baseline identities. Current 0.32 adds [ordinary inventory/detail composition](COMPONENT_COMPOSITION.md); its changed source requires its own matching verification. [ADR 0032](DECISIONS/0032-ordinary-typed-component-bridge.md), the [twenty packages](EXECUTION_PLAN.md), [full frontend](FRONTEND_VISION.md) and [acceptance gates](ACCEPTANCE.md) remain authoritative.

## Intermediate 0.31 evidence

The paths below are workspace-relative locations for locally generated/retained evidence. Ignored `artifacts/` files are outside the distributed source snapshot and are absent from a clean checkout.

The run-21cohcfn report (`artifacts/verification/run-21cohcfn/report.json`) passed 51 stages in 823.045268 seconds, with independent postverification. Source manifest SHA `55160507ed58bea613203b50302247ee562aebf163a2505e4293fa9fbd9f01c8` and source archive SHA `48dd61f01f5a4321119ac55d37dfea21df93895174a118d317b6635ef66afcee` identify that intermediate snapshot. Component conformance retained four real builds, 41 role cases/82 profile observations, 26 adversarial cases and 245 public samples; its independent audit passed.

| Actual source-bound browser capture | Retained result |
| --- | --- |
| main (`artifacts/component-browser/run-21cohcfn/main/observations.json`) | 84 attempts: 83 available, one cancelled, 69 exact matching-profile native counter joins |
| hostile text (`artifacts/component-browser/run-21cohcfn/hostile/observations.json`) | Two attempts/two native joins; actual literal-content/isolation capture |
| invalid properties (`artifacts/component-browser/run-21cohcfn/invalid-props/observations.json`) | One attempt/one native join; actual typed rejection capture |
| comparison (`artifacts/component-browser/run-21cohcfn/benchmark-first/observations.json`) | 44 actual role attempts/44 native joins, two warmups/nine serial samples, equal typed Views/16 rendered rows, strict visible-page and actual focus-state observations |

Each intermediate directory retains its independent audit proof, actual browser control/DOM capture and screenshot. Main evidence includes keyboard horizontal scrolling at 320px, reduced motion and owned-filter capture. Later testing found toolbar/Cancel focus loss; finalized `run-2wruz1ts` separately verifies the repair. These specific interactions do not establish complete accessibility or cross-platform acceptance.

## Source and eligibility

A component is ordinary checked ORIGIN source containing declarations and three monomorphic named root functions:

```origin
fn init(props: Props) -> result.Result<State, UiError> { ... }
fn update(props: Props, state: State, event: Event) -> result.Result<State, UiError> { ... }
fn view(props: Props, state: State) -> result.Result<View, UiError> { ... }
```

`Props`, `State` and `View` are concrete nominal records; `Event` and `UiError` are concrete nominal enums. Every role uses the same exact Props/State/UiError identities and canonical compiler-owned `std:result.Result`, including concrete generic arguments. Spelling alone cannot establish identity. The entry contains no executable script statements. Generic helpers, local closures and the full current 28-operation IR remain available inside role bodies.

The compiler walks every reachable exported data type, all enum variants and concrete generic arguments, including phantom arguments. Fn, opaque authority, resources and unbound type parameters are rejected throughout that graph. Every role's conservative transitive summary must exclude all eight supported host effects: buffered output, file read/create, read/create authority, authority narrowing, resource close and resource finish. An empty set does not prove totality, trap freedom, allocation freedom or a general effect system. The runtime independently supplies a fresh deny-all memory host.

`compiler/component.rs` and its eligibility module create static descriptors from the checked compilation. They have no Deserialize path. Serialized sidecars remain inspection data: editing a manifest never creates a function, type or grant. The existing native ABI 2, script Wasm families and ordinary execution/diagnostic wires remain unchanged.

## Four separate contracts

The generated schemas in `docs/schemas/component*.schema.json` are closed, provisional 0.1 families. All IDs, spans, limits, counters and Int values use canonical decimal strings. JSON Schema verifies envelope shape; compiler/runtime/auditor checks establish expected-type data, exact source relationships and nominal identity.

| Family | Exact purpose |
| --- | --- |
| `origin.component/0.1` | Checked generated Rust, target `native` or `wasm32-unknown-unknown`, fixed runtime/host ABI, `test_hooks:false`, embedded manifest |
| `origin.component-manifest/0.1` | Exact project source snapshots, concrete data descriptors, five model IDs, ordered init/update/view exports and limits |
| `origin.component-invoke/0.1` | Exactly `{schema_version,role,arguments}`; fixed role only, with 1/3/2 typed arguments |
| `origin.component-result/0.1` | A complete observed role result, with typed inner Ok/Err data, actual Core/IO/frame observations and separate bridge counters |

The manifest carries host ABI `origin.component-host/1`, runtime ABI `origin.native-runtime/2`, project context/entry, `{path,text,read_only}` snapshots, models `{props,state,event,view,error}`, and bounded sequential descriptor rows. Primitive rows are Int/Bool/Text/Unit; List references an element descriptor; nominal rows identify the IR declaration, concrete generic arguments, runtime name and all fields/variants. Finite recursive nominal fields may refer to earlier or later rows. Role metadata includes the source-bound IR function ID, symbol/path/span, parameter/result descriptor IDs and empty transitive effects. These IDs are metadata, never invocation authority.

Data is interpreted against its compiler-created expected type:

| Source value | Wire Data |
| --- | --- |
| Int | Canonical signed 64-bit decimal string; `"9007199254740993"` stays exact in JavaScript |
| Bool / Text / Unit | JSON boolean / Unicode string / null |
| List | Array of expected element Data |
| Record | Exact object of source field names |
| Enum | Exactly `{variant:<source name>,fields:<exact field object>}` |

Numbers are forbidden. Numeric-looking Text remains Text. Unknown/duplicate fields, missing fields, unknown variants, wrong arity, invalid Unicode, noncanonical integers and out-of-range Ints reject admission. No serialized function/nominal/type IDs or authority credentials are accepted.

The result has exactly 17 fields: `schema_version`, `runtime_abi`, `host_abi`, `integer_encoding`, `source_schema_version`, `role`, `status`, `stage`, `value`, `user_error`, `path`, `diagnostics`, `error`, `metrics`, `frames`, `io`, `bridge`. It never adds print output or a virtual-volume snapshot.

| Status | Stage/observation |
| --- | --- |
| `ok` | `result_encoding`; unwrapped inner Ok data in `value`, actual observations |
| `component_error` | `result_encoding`; typed inner Err UiError in `user_error`, actual observations |
| `invalid_request` | `admission`; role/metrics/frames/IO null, bridge all zero, closed admission error |
| `program_error` | `input_materialization` or `invocation`; actual source diagnostic/path, actual consumed observations, diagnostics 0.17 lineage |
| `backend_error` | Explicit bridge/runtime invariant or capacity failure; observations only when genuinely available; pre-Core stack allocation failure has null role/observations and zero bridge |

Boundary errors use `{kind,message}`, with at most 512 Unicode scalars. Kinds are `admission` for invalid requests and `backend_invariant`, `result_capacity` or pre-Core `runtime_stack` for backend errors. Internal E0399 is not relabelled as a user diagnostic. Transformed diagnostic observations name `origin.diagnostics/0.17` lineage separately; they are not ordinary numeric-wire diagnostics 0.17.

`bridge` records actual `admitted_nodes`, `materialized_nodes`, `encoded_nodes`, `invocations` and `input_value_work`. Admitted nodes count complete accepted typed arguments, excluding JSON/enum wrappers. Materialized nodes count successfully constructed source Values; field construction uses canonical field-name order. Unit counts one constructed node and zero construction work. Input work records real Core value work, including successfully consumed prefixes when construction fails. Invocations is 0/1 from actual named-call entry; an invocation-stage failure can precede that entry. Encoded nodes count the inner Ok/Err data; the validated outer Result node is excluded. Return serialization borrows the actual accepted Value and does not deep-copy it merely for JSON.

## Bounds and one-shot lifecycle

| Boundary | Maximum |
| --- | --- |
| Descriptors / descriptor work / generated source | 4096 rows / 65536 work / 32 MiB UTF-8 source; trusted lowering only |
| Request / complete response | 18 MiB / 64 MiB |
| Typed data | 262144 nodes, 64 nesting depth, 65536 List elements, 1 MiB Text, 4 MiB logical value weight |
| Internal request wire | 786448 JSON value nodes, depth 196; permits enum wrappers and envelope overhead |
| Stack / Wasm memory | 16 MiB stack first / 512 MiB memory maximum; initial memory sized by linker |
| Core | 10000 steps, 64 MiB value work, 96 runtime depth, 65536 live frame slots |

Wire map keys are at most 256 UTF-8 bytes; existing checked-source identifier admission has the same byte maximum. Strings are bounded during decoding before arbitrary data promotion. The runtime uses bounded direct decoding, releases raw request bytes before Core/clock entry, materializes values through the existing Core and preserves normal source limits/errors. Logical weight/work are not physical allocation or process-memory guarantees.

Each fresh native process or Wasm instance accepts one role attempt. The Wasm surface is exactly six functions: `origin_component_abi`, `origin_component_request_begin`, `origin_component_request_ptr`, `origin_component_run`, `origin_component_response_ptr`, `origin_component_response_len`; the same fixed i32 signatures as the script mailbox, with component ABI 1. It exports memory plus immutable linker metadata, imports only `origin_host.monotonic_ns:()->i64`, and has no reset/free/test-hook import. Host clocks use checked unsigned 64-bit BigInt, passed as the same i64 bit pattern. Wrong-state/over-cap admission preserves accepted state and allocates no replacement response.

Guest statuses 0/1/2/3 correspond to Ok, typed/source error, admission error and backend/unavailable outcomes. A complete backend-error DTO can disclose actual observations. Report-publication failure returns status 3 with no response. Hard trap, OOM, invalid clock, host failure, cancellation or Worker termination may leave final observations unavailable; retained raw bytes are forensic data, never invented cleanup or a candidate State.

Supervisor `terminal:completed` means a valid complete DTO, including failure statuses. A DTO with actual Core metrics/frames/IO has `final_observation:available`; a valid admission DTO with null Core observations has `not_started`, including pre-Core runtime_stack/status 3. Empty/invalid DTOs, hard failures and termination are `unavailable`. A controller adopts only typed Ok data after a successful View/render commit.

## Useful workbench and commit policy

`experiments/component/inventory.origin` supplies a useful bounded inventory model: typed properties, stock/filter/sort/selection/theme/reset events, domain errors and derived rows/totals. The fixed host View renderer is a library adapter. It uses text-only content and typed event construction; it does not establish a general DOM-tree language, UI syntax, framework or automatic reactivity.

The parent owns generation, Worker identity, deadline and committed state. It runs init/update in a fresh instance, holds the returned State as a candidate, calls view in a second fresh instance, validates the typed View, then commits only after the render commit succeeds. Any typed error, source/backend error, malformed return, stale generation, cancellation or unavailable outcome retains the prior committed state. A cancelled Worker supplies no final guest ledger. The first adapter copies bounded data between attempts; persistent guest state/batched roles require a separate comparison and evidence.

The host focus policy tracks owned keys, the captured node and a separate focus-intent version. New focus/pointer intent invalidates restoration even if its target subsequently disappears. Restoration respects composition and disconnected/hidden/inert/disabled targets; a disabled row action or completed Cancel needs a usable fallback that respects newer external/editor intent. These adapter safeguards are separate from controller epochs, Worker generations and wire/source versions. The finalized 0.31 actual focus/browser proof binds the repaired source. Current composition retains the policy; new source needs its own evidence.

Actual browser acceptance must retain source-bound role request/result bytes, native/AST/reference/VM semantic joins, text-only hostile content, keyboard interaction/focus, responsive UI, cancellation followed by fresh success, stale-message rejection and candidate nonadoption on every failure. DOM/tool captures and enforced CSP observations support only the interactions actually executed. Browser binary/launch metadata unavailable from the tool stays explicitly unavailable.

## Bounded frontend comparison

The comparison fixture prepares separately pinned Svelte 5.57.2/esbuild 0.28.2 dependencies with install scripts disabled, then retains the actual installed files, source lock/configuration, compiler/template/bundler inputs, generated module, esbuild graph and browser bundle. These are test dependencies, not language dependencies or a framework adoption decision. A full component client includes this genuine compiled-template build; a smoke-only run can omit it.

An optional actual browser session compares ORIGIN, plain JavaScript and the compiled Svelte template with two warmups and nine serial samples, rotating the engine order. Full ORIGIN mount/update repetitions include four fresh Workers, typed transport and evidence-retention HTTP; the JS/Svelte reducers execute in the parent. A separate render-only interval uses the same precomputed typed Views, with ORIGIN/plain JS sharing a DOM renderer. Motion is disabled for this comparison. Timing boundaries require a visible page, retain actual visibility/focus observations and fail on a 15-second frame timeout. It reports commit intervals and following animation-frame callbacks; these are not paint, INP, steady-state JIT or controlled-cache measurements. Selected fetched uncompressed asset payloads are recorded, not a complete application transfer-size claim. The independent auditor checks raw order/fixtures/receipts and recomputes median/min/max/MAD without a noisy timing-ratio threshold or universal ranking. The intermediate comparison above was actually captured/audited; changed final source requires fresh bound evidence.

## Reproduction and evidence limits

The compiler commands inspect or emit checked source:

```text
origin project-component-manifest experiments/component/inventory.origin
origin project-component-native experiments/component/inventory.origin --json
origin project-component-wasm experiments/component/inventory.origin --json
python -X utf8 tools/build_component.py experiments/component/inventory.origin --target native --out artifacts/component-native
python -X utf8 tools/build_component.py experiments/component/inventory.origin --out artifacts/component-wasm
python -X utf8 tools/component/prepare-dependencies.py
python -X utf8 tools/component_demo.py
python -X utf8 tools/audit_component.py
python -X utf8 -m unittest discover -s tools -p "test_audit_component.py"
```

Builders retain exact compiler/source/runtime/lock/generated-code/toolchain/sysroot/profile/flags and actual successful Cargo logs. The independent `audit_component.py` reads bounded opened regular files and hashes without importing producers or executing recorded commands. It rederives concrete descriptors/model/export relationships from retained typed IR, checks the sealed canonical Result, recomputes exposed effect closure/address-taken targets, validates expected-type data/bridge costs and joins actual native/Wasm/browser observations. A closed inventory semantic oracle also checks interactive outcomes; matching-profile native counter joins are counted only where the exact source/request/profile evidence exists. Ordinary-source TEST wrappers execute actual init/update/view through AST/reference/VM, with independently reconstructed quoted literals and typed transcript decoding; their wrapper construction/printing counters are separate from direct entry counters. The effect query shares compiler analysis; this audit is not an independent higher-order effect proof. Likewise all execution paths share value/IO primitives and do not constitute independent runtime implementations.

The full original inventory conformance client retains 41 role requests across both native/Wasm profiles, four genuine build receipts, 26 adversarial/lifecycle/clock cases and 245 public captures. Fifteen malformed admissions also run against release Native and compare exact rejection DTOs with Wasm; no Core/clock/ledger is invented. Finalized 0.31 passed its identified corpus; current source receives fresh verification. Use `audit_component.py --browser-report PATH --browser-control PATH` for the original inventory browser. Private receipts/observations stay outside public schema sample directories. Composition has a separate client and independent audit.

The 0.30/0.31 archives and baselines remain preserved. Current package consumers explicitly map 0.32 ordinary execution to 0.17 while historical 0.27/0.28 stay 0.16; unknown versions remain rejected. Existing component wires and Native ABI are unchanged. Exact reports determine counts/status. Full layout/style/motion/accessibility/i18n/assets/graphics, renderer performance, SSR/hydration, services/systems/concurrency and broader human/agent pilots remain in the founding scope.
