# ADR 0004: typed value-list and text-processing experiment

Date: 2026-10-12. Status: accepted for experimental package 0.4.0; full-language objective active. No permanent type, ownership, error/effect, standard-library or backend commitment.

## Problem and alternatives

Scalar algorithms and file modules could not process ordinary sequences or parsed text data. Alternatives were immediate ownership/borrow checking, managed shared mutable collections, persistent immutable-only data, or a bounded homogeneous value-list experiment. The first two require foundational alias/lifetime/destruction decisions; persistent-only data changes algorithm ergonomics before useful tasks are available. A copied-value list gives predictable isolation and supports actual sorting/filtering/text tasks while representation choices remain reversible.

## Decision

Introduce nested `List<T>` with concrete static types, contextual empty literals, indexing, explicit mutable-root indexed assignment, value concatenation and structural equality. Keep parameters/let immutable and forbid implicit conversions or shared mutation. Text indexing/length/slicing count Unicode scalar values and do not imply grapheme indexing. Reserve a closed set of pure collection/text intrinsics plus print/assert; provide formal positional type-relationship metadata and concrete per-call expression types.

Use borrowed internal reads for named list paths/length, while copying values that escape as owned language values. Cache logical list weight privately, preflight every changed ancestor, and bound counts/value work/result text. Build module export interfaces once, sharing them across aliases and resolving imported calls on demand, so rich signatures are not copied across an alias/export Cartesian product.

Bump standalone wire families to 0.4 and project families to 0.2 for recursive types, intrinsic contracts and indexed-write syntax. Recheck all existing single/project rename invariants against the new types and builtin IDs. Keep IO, recoverable user errors and general generic functions outside this experiment rather than accidentally defining those foundations through host behavior.

## Costs, evidence and reversibility

Costs: copied owned lists can be expensive, result-producing push is not an amortized in-place collection API, only Int/Bool/Text/Unit/List are available, parse/assert failures terminate execution, Text scalar indexing can be linear, Unicode whitespace tables follow the host, and interpreter limits reject some valid large programs. No native performance or production-memory advantage is claimed.

Evidence: the two-file numeric text-processing example; generated sort/sum and nested-update/copy oracles; contextual empty/nested type checks; bounds and evaluation order; Unicode/CRLF; list/text growth and cumulative work limits; indexed-write metadata and source-preserving single/project rename; and many aliases sharing one export interface. PROGRESS records executed debug/release/CLI checks.

Source/type/parser/runtime/DTO boundaries keep this experiment replaceable. Before production resource/type/error commitments, compare the same mutable graphs, resource lifetimes and application tasks under owned/borrowed, managed-sharing and persistent representations, then obtain the owner's required foundational decision. Continue parser recovery/formatting, practical IO/error experiments, records and tooling baselines while the full scope remains intact.
