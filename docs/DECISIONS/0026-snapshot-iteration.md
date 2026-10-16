# 0026 — Snapshot List/Text for iteration

Status: experimental implementation, 2026-10-14. No permanent iterator, borrowing or asynchronous protocol chosen.

Indexed while loops can express collection traversal but repeatedly expose counter/bounds/control boilerplate. The checked language already has homogeneous copied Lists, Unicode Text, explicit closure captures and all-exit resource cleanup. A useful next abstraction must preserve those guarantees across every execution path and source/tooling consumer.

| Candidate | Benefit | Unresolved cost |
| --- | --- | --- |
| Owned List/Text snapshot iteration | Predictable once-only evaluation, stable traversal under source mutation, immutable typed items and distinct closure captures; available kernel/targets | Snapshot value/copy cost; finite current built-in iterable providers |
| Live indexed/borrowed iteration | Potentially avoids a source copy and supports direct mutation | Aliasing, invalidation, mutation/capture/lifetime rules and target representation need comparison |
| General iterator/trait protocol | Extensible reusable/lazy providers and richer abstractions | Trait/coherence, ownership, yielded-resource and failure/cancellation rules need source integration |
| Continue explicit while/index code | Existing transparent operations | Repeated counters and manual control/bounds interactions hinder concise source |

Implement `for name in value { body }` for List/Text snapshots. Evaluate the collection once outside the body scope, introduce a fresh immutable item for every iteration, retain existing no-shadowing and all-path return rules, and apply normal resource/capture restrictions. Unicode Text produces one-scalar Text values without materializing a character List. Charge/tick each item at the binding source span. All control/resource exits use the existing protocols.

Expose loop binding identity/types in semantic snapshots and structured `for`/iteration-slot cleanup in IR. Advance affected syntax/semantic/edit/IR/native contracts explicitly. Native Rust control flow uses the same owned iterator/value metering rather than an IR-operation interpreter. Verify exact outputs/errors/logical metrics, malformed representation rows, source/rename/recovery/editor behavior and physical writer outcomes across engines.

Founding section 26 allows this isolated reversible experiment. It is not a permanent rejection of iterator traits, live/borrowed iteration, generators, mutable captures or asynchronous iteration; those alternatives remain in the full execution plan. A future permanent policy still requires compared concrete evidence and an owner decision.
