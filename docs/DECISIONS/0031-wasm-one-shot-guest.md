# ADR 0031: one-shot compiled Wasm guest experiment

Status: reversible 0.30 implementation experiment; current full-corpus audit/gate pending. Actual preliminary Node/browser smoke observations are source-bound and do not verify subsequent edits. This records engineering choices, not permanent language/backend/UI policy under [founding section 26](../FOUNDING_PROMPT.md).

## Problem and retained scope

The 0.29 virtual host and native-dependency-free library compile on the Wasm target, but library compilation alone does not execute a program or establish guest exchange, stack limits, exact Int64, browser output or termination behavior. The next target must execute all 28 current IR operations and 27 intrinsics with generics, closures, iteration, diagnostics, logical costs, authority and normal resource cleanup preserved. The entire typed frontend and twenty-package scope remain attached to the objective.

## Compared alternatives

| Adapter | Concrete benefit | Additional obligation / tradeoff |
| --- | --- | --- |
| Rust AOT to core Wasm | Reuse checked static control-flow emission and trusted portable value/IO kernel; actual engine validation | Toolchain/sysroot/build provenance, generated-code size, explicit clock and linked stack/memory limits; shared kernel limits implementation independence |
| Direct Wasm emission | Control instructions/layout without the Rust source intermediary | Implement and validate the full ABI, arithmetic, data, generics/closures, resources, diagnostics and metering rather than accepting a reduced toy language |
| WASI adapter | Existing command/system host interfaces may suit future CLI/server tasks | Explicit preopens, capability mapping, host versions and termination/persistence semantics; browser embedding still needs an adapter |
| JavaScript target | Direct browser debugging and application integration | Exact Int64/BigInt, value/copy/resource/error behavior and policy-equivalent execution need a complete mapping; browser convenience alone is not equivalent evidence |

## Chosen bounded implementation

Use Rust AOT to `wasm32-unknown-unknown` as a reversible target. A checked source artifact owns the program; an 18 MiB strict virtual-volume request owns data only. Six exports implement one Fresh/Input/Running/Done attempt without free/reset or caller pointers. Production imports only a checked u64 monotonic clock through an i64 bit pattern; separately classified test builds add a checkpoint. A64 MiB fallible result DTO encodes every integer observation as a canonical decimal string and names source-contract lineage separately from native execution 0.17. Native ABI2 remains unchanged.

Provision a 16 MiB stack first, linker-sized initial memory and 512 MiB maximum, with aborting panic profiles. The supervisor owns Worker generation, deadline, terminal outcome and disposal. Normal language errors retain actual snapshots; hard traps/OOM/host failures/termination may leave final observations unavailable. No destructor, zero-ledger, filesystem persistence or universal engine/process-memory guarantee follows.

## Acceptance and evidence

Compare 35 current corpus cases in both Wasm profiles with fixed output/error/snapshot oracles and an explicitly shared debug-native oracle, preserving nonelapsed counters, IO/resource events and frames. Retain 26 adversarial/lifecycle cases, full operation/intrinsic graph coverage, actual Node execution and real browser observations. Fixed mutation probes remain visibly distinct from compiler-built guests. An independent bounded Python reader/auditor must validate binaries, sources, tools/sysroot, locks/flags/logs, exact raw responses, probes and browser/native relationships without importing producers or executing receipt commands. Mutations exercise malformed lengths/state/number encodings and unavailable-outcome honesty.

See [WASM_GUEST.md](../WASM_GUEST.md) for the exact contract, reproduction and safety/evidence limits. Final reports determine executed counts and status; preliminary smoke is not a completed gate. Additional binary/tool metadata or actual browser interactions cannot be invented when unavailable.

## Consequences and owner boundary

This experiment can be replaced with direct Wasm, WASI or JS while preserving source semantics and evidence. It does not decide stable memory/layout/FFI, source concurrency, a general effect system or permanent frontend syntax/reactivity/rendering. Ordinary typed State/Event/View functions are the next demonstrator; all requirements in [FRONTEND_VISION.md](../FRONTEND_VISION.md), [EXECUTION_PLAN.md](../EXECUTION_PLAN.md) and [ACCEPTANCE.md](../ACCEPTANCE.md) remain. Permanent foundational commitments still require alternatives and owner review under section 26; reversible implementation and verification continue autonomously.
