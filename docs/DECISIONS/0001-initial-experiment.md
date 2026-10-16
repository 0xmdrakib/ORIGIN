# ADR 0001: one source-derived scalar vertical slice

Date: 2026-10-12. Status: accepted for the initial experiment only. The project owner has already authorized narrow reversible implementation; this ADR does not approve a permanent type, memory, resource, error, effect, backend or frontend model.

## Problem

Test whether one source snapshot can consistently support execution, typed inspection and a validated machine edit without building unrelated language/runtime/tool stacks or committing to a costly backend. The starting workspace is empty; Rust 1.94.1 and the needed pinned Serde crates are available locally.

## Decision and alternatives

| Experimental choice | Alternatives considered | Why now / consequences |
| --- | --- | --- |
| Rust host in one Cargo package | Python/TypeScript for iteration, C++ for native infrastructure | Available safe host, typed invariants and reproducible tests; slower edit/build than some scripting hosts, host code complexity; no Rust user-language commitment |
| Source plus retained tokens and AST | Full lossless incremental CST, AST only | Tokens preserve comments/formatting without new parser infrastructure; AST-only would lose trivia; current parse errors stop the pipeline and incrementality is deferred |
| Statically checked immutable scalar subset | Dynamic/gradual prototype, immediate ownership/generics | Small resolver/checker demonstrates meaningful semantic facts; cannot evaluate shared resources or complex programs; no permanent type foundation chosen |
| Checked interpreter | JavaScript emission, native LLVM/Cranelift, custom VM | Observable semantics with few dependencies, no ABI choice; slow dispatch, text cloning and buffering; no performance claims |
| Exact-source edit precondition and snapshot byte IDs | Hash revision only, persistent UUIDs, syntax anchors | Exact text eliminates hash-collision staleness concerns; simple IDs make lifetime explicit; request size grows with file and IDs shift after edits |
| Pure single-file rename preview with recheck/binding verification | Regex/text rename, direct disk writes, full multi-file server | Exercises semantic consistency and prevents type-correct name capture without filesystem race/rollback claims; limited operation coverage |
| Serde/serde_json with pinned graph | Manual JSON serializer or broad CLI/compiler frameworks | Reliable standard encoding/decoding and little infrastructure; public schema must be managed rather than inferred to be permanent from Rust structs |

## Validation and reversibility

Acceptance: actual executable example, type-invalid structured error, exact token reconstruction, deterministic syntax/semantic output, resolved dependency records, scope-sensitive rename, stale/conflict rejection and unchanged example execution. Tests include negative arithmetic and recursion/size limits. Commands and actual results are recorded in PROGRESS.

These choices can be replaced at the parsing, checking, runtime or transport boundary. Preserve a reference semantic corpus when introducing another execution path. Version schemas when their meaning changes; never silently reinterpret existing IDs. The original founding vision remains the requirement baseline.

## Maintenance and approval implications

Costs are the checked interpreter's deliberate limits, no incomplete-source IDE model, no persistent identity, no formal soundness proof, and no source apply transaction. These are visible in documentation and tests. Replacing internals is routine experiment work; adopting production memory/ownership/errors/effects/type foundation, authoritative graph semantics, long-term backend or frontend programming model requires alternatives, evidence and owner approval under founding §26.
