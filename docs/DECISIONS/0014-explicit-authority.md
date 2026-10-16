# ADR 0014: passed directory authority experiment

Status: provisional and reversible, implemented in package 0.13. Permanent resource/effect/security decisions remain subject to founding section 26 and owner review. This experiment supplies code and evidence before that decision.

## Problem and alternatives

The 0.12 file task can propagate typed errors, but a helper can use every host root through ambient `std:io`. Its signature does not express the subset of authority it receives. We need an executable comparison on the same task, without treating readable signatures as an OS isolation proof.

| Alternative | Benefit | Cost / boundary |
| --- | --- | --- |
| Retain whole-host ambient roots | Simple compatible scripts and no new types | Helpers can use the entire grant; narrowing arguments cannot contain them |
| Passed opaque directory tokens | Separate read/create signatures, explicit delegation/narrowing, compiler metadata and bounded revocation evidence | Tokens are copyable; requires disabling ambient APIs; path-based implementation retains races |
| Native directory handles / capability library | A concrete basis for descriptor-relative lookup and stronger containment | Platform/dependency review, handle lifecycle and race tests required; not supplied by merely wrapping paths |
| Borrowed/affine resource scopes | Potential static lifetime/cleanup discipline and restricted retention | Needs a general ownership/control-flow model, including Result propagation, traps and cancellation |

A relevant implemented baseline is cap-std: operations use a directory capability and the documentation distinguishes protected operations from ambient acquisition and arbitrary untrusted Rust. ORIGIN has not adopted its implementation or guarantees. [cap-std README](https://github.com/sunfishcode/cap-std/blob/main/README.md).

WASI's filesystem design describes descriptor resources and operations relative to descriptors. It is a useful target/interoperability comparison, not evidence that ORIGIN's current path tokens implement that design. [WASI filesystem imports](https://github.com/WebAssembly/WASI/blob/main/proposals/filesystem/imports.md).

## Reversible choice

Implement opaque nominal declarations and compiler-owned `std:fs` read/create tokens in the checked interpreter. Only entry code acquires configured roots; helpers receive values. Narrow existing descendant directories and retain typed partial-write errors. Safe host APIs seal issuer/generation/kind; clones share limits; host-wide revocation invalidates existing generations even when audit storage is full.

Retain the existing compatibility mode and add explicit `--explicit-io`, which denies legacy ambient operations. This avoids silently changing old scripts while making the isolation premise inspectable in execution reports. An independent test deliberately demonstrates ambient bypass under compatibility mode and its denial under explicit mode. The default can change only through a separately reviewed compatibility decision.

Do not choose affine ownership, destructors, file-handle APIs or a permanent effect syntax in this step. Canonical-path scopes remain an acknowledged implementation boundary. The next experiment must compare pinned directory operations and cleanup on normal return, propagated errors and traps; concurrency/cancellation need their own specified cases.

## Evidence and acceptance

[AUTHORITY.md](../AUTHORITY.md) defines exact APIs, restrictions, budgets, schema migrations and remaining boundaries. Rust/compiler/editor tests plus the independent real-file/CLI/LSP client check opaque forging, wrong kind/issuer/generation, shared limits, narrowed paths, bootstrap restrictions, mode bypass and recorded parent/sequence relations. Full verification remains mandatory; Windows local results do not establish portable race safety, a universal security claim or measured performance.

Future changes must preserve explicit trust boundaries and real failing-path tests. Owner decisions may replace this syntax/policy after reviewing these concrete alternatives; an experimental implementation is not permanent approval.
