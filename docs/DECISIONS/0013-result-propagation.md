# ADR 0013: canonical Result and explicit early-return propagation

Status: reversible implementation in ORIGIN 0.12; no permanent language-wide error, resource, effect or memory choice is approved.

## Problem and resulting behavior

Generic containers from 0.11 reduce duplicated data/signatures, but repeated nested matches obscure an ordinary read/parse/write pipeline. `expression?` now unwraps success or returns its complete error from the current Result-returning function. The error type must match exactly. Typed operator metadata, exact-source edits, evaluation order and retained physical IO observations are part of the experiment.

## Prior art and alternatives

Rust documents a postfix propagation expression that branches between producing a value and returning to the caller through its Try mechanism. ORIGIN's experiment uses one canonical library type and exact error identity; it does not implement Rust traits, residual conversion or its memory model. See the [Rust Reference](https://doc.rust-lang.org/reference/expressions/operator-expr.html#the-try-propagation-expression).

Zig documents prefix `try` on an error union, with explicit early return as an equivalent form. This illustrates another surface/type design; ORIGIN does not adopt error sets or an error-union representation. See [Zig's language reference](https://ziglang.org/documentation/master/#try).

| Approach | Benefit | Costs and experiment decision |
| --- | --- | --- |
| Explicit exhaustive match everywhere | Already checked, flexible error mapping and continuation | Repetition in pipelines; retained baseline and generated equivalence oracle |
| Recognize any enum named Result/Ok/Err | Easy apparent syntax | Accidental structural protocol, surprising rename behavior and hidden obligations; rejected |
| Annotate user enum propagation roles | Explicit extensibility and source-owned roles | New role/coherence/representation contract before a baseline; retained alternative |
| Canonical read-only generic library Result | Stable declaration identity, useful source library and inspectable narrow contract | Import needed; user/legacy enums need explicit adapters; chosen reversible experiment |
| General Try/interface with implicit conversions | More abstraction and error composition | Coherence, conversion, effects and diagnostics research; no implicit conversion chosen |
| Exceptions/effect handlers | Different composition/cleanup tradeoffs | Unwinding, resource/cancellation and foreign-boundary obligations; no permanent decision |

## Integration and validation

The standard registry generalizes existing read-only IO ownership to Result. Canonical IDs derive from parsed source; `?` publishes source-bound typed contracts and references. Functions remain rigidly checked, inference uses local error context, and immutable checked snapshots remain authoritative. Error signals and traps are distinct in the development interpreter; only the callee body boundary catches its own propagation, after argument evaluation. Later work is skipped and pending assignments remain uncommitted; earlier physical effects remain real.

Bare Result expression statements require explicit handling or acknowledgement. This catches a common ignored-call mistake, but is not a global must-handle guarantee. Unused bindings/aggregates/consumers require separate analysis. No exception capture, automatic destructor, rollback or OS isolation is implied.

[ERROR_PROPAGATION.md](../ERROR_PROPAGATION.md) specifies syntax, precedence, diagnostics, bounds, revised schemas and exact evidence. Targeted/generated/manual-match tests, real-file host oracles and independent CLI/framed-LSP edits cover both success and failure. The prior collecting batch remains a different valid caller policy.

## Reversibility and next work

The source/wire revision explicitly isolates this decision. The protocol can be replaced by user-declared roles, trait-like bounds or another error surface after comparative evidence and owner review, while retaining source identity, evaluation/IO semantics and negative/oracle scenarios. Next compare stronger passed-authority/resource-lifetime boundaries on the same task; separate static effects, runtime grants, cleanup and OS confinement before broader IO/FFI/concurrency commitments.
