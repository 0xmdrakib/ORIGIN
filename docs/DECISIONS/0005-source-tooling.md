# ADR 0005 — Separate diagnostic recovery and verified formatting

Status: implemented reversible experiment in package 0.5.0. The core grammar and checked wire families are unchanged. This does not settle a permanent CST/incremental representation, style policy or production IDE architecture.

## Problem and alternatives

Strict parsing stopped at the first error, preventing useful outlines on damaged editor input. No formatter existed. Feeding an incomplete tree into semantic compilation would weaken the checked-source invariant. An AST-only pretty printer would discard comments and concrete spelling; regex-only whitespace changes could merge operators or damage generic-close contexts.

Alternatives were a full new error-tolerant CST immediately, parser error-node extensions to the executable AST, token-only layout without verification, or a separate bounded recovery view and strict parser-informed formatter. A full CST remains a strong future candidate, but it needs deliberate incremental identity and comment-attachment experiments. Executable error nodes would expand semantic/runtime responsibilities prematurely.

## Experiment

Keep strict parse/check/execute/rename authoritative and unchanged. A separate snapshot retains all source bytes and invalid lexical regions, synchronizes after damaged statements and returns bounded diagnostics plus a best-effort AST. It cannot be passed to the interpreter or rename. Raw diagnostic ranges belong to the exact source snapshot; clients derive positions using their negotiated encoding.

Reuse strict parser normalization/type-angle locations to format original tokens and comments. Reparse and compare normalized non-whitespace token/comment sequences before returning an exact-source preview. Canonical whitespace changes snapshot offsets; consumers reinspect. Add a non-mutating CI check and explicit new protocol families instead of silently changing existing checked envelopes.

## Costs and evidence

Recovery is conservative, can omit later constructs and can emit secondary diagnostics; it is not yet a lossless error CST. Formatter layout has fixed indentation and no width wrapping; CR comment endings normalize to LF. Scanning/parsing/verification repeats work, with no performance advantage claimed. Source/output/depth/diagnostic limits bound selected work, not total process memory or time.

Tests exercise malformed mutations, Unicode/CRLF, skipped invalid strings, later declarations, block ownership, failed headers, truncation, AST preservation, idempotence, existing rename workflows and original/formatted project outputs. New golden envelopes and schema documents make the boundary reviewable. [TOOLING.md](../TOOLING.md) specifies observable behavior; PROGRESS records actual command results.

Next compare retained-token recovery with an explicit error CST on real editor changes, add LSP navigation from the existing project graph, and evaluate incremental parsing/identity with ambiguity tests. Broader records/errors/IO work remains required; this tooling experiment cannot substitute for the complete language.
