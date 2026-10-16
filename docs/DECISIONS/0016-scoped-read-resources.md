# ADR 0016: scoped native read ownership and non-escaping borrows

Status: provisional, implemented in 0.15. Permanent ownership, memory, effects and error/cleanup decisions remain subject to founding section 26 and owner review.

The 0.14 directory backend pins authority and releases temporary host files, but source programs cannot retain a native reader across operations or describe its cleanup. The same file task should process lines and demonstrate deterministic release before publication, including error/trap paths.

| Alternative | Benefit | Cost / boundary |
| --- | --- | --- |
| Whole-file values | Simple copied data; host call owns file lifetime | No retained cursor or source resource boundary |
| Manual close/defer | Flexible cleanup composition | Forgotten/duplicated close, escaped borrows, cleanup failure and exhausted-fuel semantics need rules |
| Scoped acquisition with borrowed leaf parameters | Readable owner, helper composition, all-exit release and simple escape checks | No owned transfer or generic/captured resources yet |
| General affine/borrow/region model | Rich reusable ownership and static lifetime relationships | Requires broader capture, generic, alias, layout and concurrency work before a permanent choice |

C# documents scoped using disposal on block exit, exception and return, illustrating the usefulness of an explicit lifetime boundary. ORIGIN does not adopt its interface or object-lifetime model. [C# using reference](https://learn.microsoft.com/en-us/dotnet/csharp/language-reference/statements/using).

Rust specifies drop scopes and inside-out cleanup when scopes are exited. It provides a concrete comparison for resource ordering, not approval of Rust's whole memory model for ORIGIN. [Rust destructors reference](https://doc.rust-lang.org/reference/destructors.html).

Implement resource nominal types and `using file = fs.open_read(...) { ... } else error { ... }` for the first retained read-only resource. Non-generic direct parameters borrow; alias/container/return/envelope escape and unrestricted generic resource arguments are rejected. Acquisition is compiler-owned, native handles remain sealed, and no source manual close can invalidate a borrow early. The explicit failure branch avoids pretending a generic copied Result can own a resource under the current type rules.

Close runs as bounded native ownership release on normal/return/break/continue/propagation/trap exits. It consumes no evaluation budget, executes no arbitrary user cleanup, and does not replace the pending result/diagnostic. A run checkpoint covers temporary acquisition failures and preserves host-owned preexisting readers. Shared native byte/attempt limits, 32 live readers and at most 512 open/close events bound the prototype. Read-only drop does not settle dirty-write close failures, rollback, cancellation or asynchronous cleanup.

[RESOURCES.md](../RESOURCES.md) defines the exact source/runtime/tooling contract. Tests and independent real-file/CLI/LSP consumers compare physical bytes, resource order, lifetime metadata, checked edits and all relevant failure paths. Ordinary nested statement stack safety is preserved through boxed using data and dedicated parser/checker/runtime helpers. A passing local corpus does not replace a general soundness proof, cross-platform/race tests or security review.

Extend toward owned transfer, generic borrow/capture constraints, custom resources, streamed writers/close failures and structured cancellation with concrete alternatives and evidence. This source experiment remains replaceable; it does not shrink the full language objective or constitute permanent owner approval.
