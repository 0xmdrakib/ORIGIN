# ADR 0003: immutable file-module and cross-file rename experiment

Date: 2026-10-12. Status: accepted for experimental package 0.3.0. Full-language objective remains active. No production package/backend or authoritative semantic-representation commitment is made.

## Problem and alternatives

The single-file semantic experiment could not express or validate a change across a real module boundary. Alternatives were a package-manager-first design, implicit globally visible files, manifest-only imports with no source syntax, or a small explicit file-import graph. Package resolution introduces versioning/network/lockfile policy before a useful project workflow exists; implicit global files weaken name and dependency boundaries; manifest-only imports hide a source dependency from ordinary readers.

## Decision

Use `import "relative.origin" as alias;` and `alias.function(...)`, all functions exported experimentally. Each file is checked against the signatures of its explicitly imported files. Keep each source AST/semantic view local, qualify IDs for project inspection, and lower a separate linked AST for the existing development interpreter. Runtime error ranges map back to the originating file.

Forbid script statements in imported modules. This avoids choosing initialization/effect ordering and allows cyclic function imports without a loader execution phase. Use portable normalized root-relative paths, bounded graph/source discovery, and canonical-root checks in the disk adapter. An in-memory API allows tests/clients to work without filesystem mutation.

Project rename accepts the complete exact reachable-source map and returns a validated multi-file preview. Reparse/check every module and preserve mapped declaration types and reference bindings before returning. Keep disk apply out until concurrency, rollback and recovery have concrete semantics. Use separate project/project-semantic/rename protocol families; do not silently change the standalone semantic ID contract.

## Costs, evidence and reversibility

All-functions visibility, path identity, no imported globals, ASCII module paths, one qualifier, no reexports and no incremental analysis are experimental restrictions. Cloning source/ASTs and linearly looking up runtime functions are not production performance choices. Disk loading is a capture of strings, not an atomic filesystem snapshot or security sandbox. Aliases have explicit module metadata but no alias-rename operation yet.

Tests cover same-named functions, cyclic mutual recursion, entry execution in a cycle, all-module checking, caller versus callee diagnostic attribution, evaluation order, lossless qualified calls, alias collisions, relative paths/root escapes/case conflicts, missing files, graph/source/depth limits, shared runtime bounds, cross-file rename/staleness/conflicts and Unicode/CRLF preservation. The public CLI demo renames a function across three files and checks unchanged example output. PROGRESS records actual results and broader missing work.

The loader, module protocol and private lowering are separate from parser/checker/runtime primitives. Later package, privacy, initialization and backend alternatives can replace this experiment without treating its restrictions as permanent design conclusions. Data structures, practical standard-library tasks, incomplete-source tooling and an existing-language baseline remain next evidence priorities.
