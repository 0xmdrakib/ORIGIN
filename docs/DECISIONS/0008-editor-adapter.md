# ADR 0008: versioned editor overlays and LSP adapter

Status: implemented **reversible experiment**, package 0.8. No production semantic authority, persistent identity, disk transaction or foundational language choice is committed.

## Problem and alternatives

Compiler inspection and rename previews existed, but an ordinary editor could not ask for a definition/reference or supply unsaved dependencies. Adding parallel name-search logic would diverge from checked binding truth. Requiring every editor to implement ORIGIN's complete private model would increase adoption work.

1. Keep CLI-only queries: smallest transport cost, but no interoperable live editor workflow.
2. Add a custom resident query protocol: easier ORIGIN-specific exact snapshots, but every editor needs an adapter and encoding/lifecycle rules.
3. Adapt LSP over stdio to immutable checked project snapshots: established editor boundary and position/version conventions, at the cost of protocol state, capability negotiation and less precise closed-file apply preconditions.

Choose option 3 for an isolated adapter while retaining the existing exact-source inspection/edit APIs. Ordinary protocol fields do not replace the compiler's semantic structures. This is established LSP functionality, not an originality claim.

## Implementation and invariants

`compiler/editor/` separates byte/code-unit positions, local file URIs, framed IO, checked navigation and the session. `origin-lsp` owns versioned document text. Reachable disk modules are read through the project loader with overlays; source ASTs and typed models remain unchanged. Definition/reference lookup follows resolved symbol IDs; module qualifiers use existing module reference metadata. No program execution or source writes occur in the adapter.

Incremental text changes commit as one validated batch; stale/invalid updates disable semantic project answers until a newer full replacement or close. Rejected oversized opens retain ownership without retaining their oversized text. Exhausting the document count stops the process instead of falling back to unowned disk text. Canonical containment validates disk/overlay paths while retaining lexical module identities, so in-root aliases do not silently lose their buffer edits.

Each semantic request rebuilds from current buffers/disk. This trades latency for simple freshness and coherent checked graphs. A last-good graph could provide more incomplete-edit navigation but would need explicit old/new identity/range mapping. It is deliberately not passed off as current. Source recovery independently supports outlines/formatting; no recovered AST becomes checked truth.

## Costs and evidence limits

The server is sequential and bounded; it has no incremental compiler, cancellation worker, project discovery or persistent cache. Large-project responsiveness and interactive editor usability are unmeasured. Host text duplication remains. Multi-error project checking, completion and debugger work remain separate tasks.

Rename reuses the existing compiler validator and returns standard client-owned edits. Versioned open documents improve staleness handling; closed null-version files and unversioned clients do not receive an exact-source CAS guarantee. A client apply failure can partially change a workspace. The adapter neither writes files nor claims transaction/crash recovery or arbitrary behavior preservation.

Regression/process tests and the independent Python client demonstrate live overlays, Unicode encodings, cross-file queries, invalid dependency recovery, versioned edits and copied-project execution. Early test fixtures incorrectly used unsupported block comments; they were corrected to supported comments/Text literals, without changing the language to satisfy tests. Further review caught the oversized-open ownership gap and lexical-alias key issue before final checks. See [EDITOR.md](../EDITOR.md) and [PROGRESS.md](../PROGRESS.md).

## Next work

Run an actual editor pilot, measure rebuild/query latency before caching, compare the same tasks with a mature existing-language server and add cancellation/error-tolerant navigation only with explicit snapshot semantics. Practical IO/resource/authority experiments remain the next language capability; editor transport does not satisfy those requirements.

The managed Windows host denied junction creation during the optional OS regression setup. The retained test is explicitly ignored here; this limitation is recorded in EDITOR/PROGRESS and is not included in the passing-test count.
