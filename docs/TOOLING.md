# Experimental source and editor tooling in 0.8

Package 0.5.0 introduced syntax recovery and a verified formatter. Package 0.6.0 added record syntax. Package 0.7.0 adds enums/match and revises payloads: standalone families 0.7, project families 0.4, recovery/format families 0.3. Package 0.8 adds a stdio LSP adapter with versioned unsaved buffers and checked project navigation/rename; existing wire shapes stay unchanged. See [EDITOR.md](EDITOR.md). Checked source remains authoritative. This is not a complete IDE, incremental parser or permanent style policy.

## Strict compilation and diagnostic recovery

`parse`, `compile`, project checking, execution and rename retain strict first-error behavior. A `Compilation` is still constructed only from fully parsed and type-checked source. The separate `parse_recovering(source)` API returns `RecoverySnapshot` for tooling; no execution or edit API accepts that snapshot as checked truth.

```powershell
origin recover examples/tooling/broken.origin
origin recover examples/tooling/broken.origin --json
```

Human output renders multiple source diagnostics; machine output is `origin.syntax-recovery/0.7`. Exit 0 means the syntax pass found no errors, and exit 1 means lexical/parser errors or a truncated recovery. This command does **not** check types, resolve imports, load a project or run a program. A syntactically valid `let x: Int = false;` passes recovery and fails `check`.

The envelope contains exact `source`, `tokens`, best-effort `program`, `diagnostics` and `diagnostics_truncated`. Token kinds are the ordinary syntax token names, or null for an invalid lexical region. All original bytes, including invalid regions/trivia, partition into source ranges plus a zero-width EOF. Invalid characters consume a complete UTF-8 scalar. Malformed closed strings retain their whole invalid region; unclosed strings stop at CR/LF or EOF so later lines can be examined. Strict lexing keeps its previous first-error behavior, so its string diagnostic can differ from recovery.

The shape is defined in [recovery.schema.json](schemas/recovery.schema.json). It references the existing [syntax.schema.json](schemas/syntax.schema.json) by local URN `urn:origin:syntax:0.7`; schema consumers must register that document alongside recovery. These are local schema identities, not network endpoints. Recovery diagnostics contain raw `code`, `message`, `span` and nullable `help`; clients derive source positions, while human CLI rendering supplies line/column/context.

Parser recovery synchronizes at semicolons, enclosing braces and later declaration/statement starts, using delimiter balance and selected line boundaries. It returns a closing brace or declaration token consumed as an unexpected expression to its enclosing parser. Failed function headers skip their balanced bodies instead of promoting those bodies into the script. Successfully recovered function bodies can retain subsequent statements. No missing delimiter or executable error expression is synthesized.

The partial AST can omit damaged constructs and can span skipped invalid lexical regions. It is an approximation for outlines/navigation, not proof that the retained code is valid. Unclosed blocks can hide later constructs; synchronization can produce secondary diagnostics. An error-tolerant CST with explicit error nodes and incremental identity remains future work.

Each scan/parser phase records at most 100 diagnostics. Discovered diagnostics are merged in source-position order, repeated identical missing-closer messages are coalesced, and output is capped at 100 entries. `diagnostics_truncated` signals exhausted recovery/reporting capacity; more regions may remain unanalyzed. The returned entries are not a guarantee of every error or the first 100 errors in the source. The public API's `syntax_valid()` is true only for an empty diagnostic array and a false truncation flag. Consumers must apply both conditions. The existing 1 MiB source and syntax-depth bounds remain in force; these are not global memory/time quotas.

## Verified formatter and CI check

```powershell
origin fmt examples/data/stats.origin
origin fmt examples/data/stats.origin --json
origin fmt examples/data/stats.origin --check
```

`fmt FILE` prints canonical source to stdout and never changes FILE. JSON mode returns `origin.format/0.4` with exact `base_source`, `formatted_source`, `changed` and a validation statement. `--check` exits 1 with E0601 when formatting differs; it exits 0 when already formatted. In JSON mode that failure uses the ordinary diagnostic envelope; successful checks return the format preview with `changed: false`. Usage follows `fmt FILE [--check] [--json]`.

The preview shape is defined in [format.schema.json](schemas/format.schema.json). Schemas describe transport shape; the formatter's actual reparse/token checks establish its validation result for this subset.

The formatter requires valid syntax and works on individual importing files without loading dependencies or requiring type-correct code. It uses the strict parser's normalized punctuation and marked type angles, preserving all identifiers, integer spellings, text escapes, parentheses, operators and comment order. In a type-close context, maximal-munch `>=` is privately split so `List<Int>=[]` can become `List<Int> = []`; comparison `>=` remains one operator. The ordinary lossless syntax view still retains the original tokenization.

Layout uses four spaces per block/continuation nesting level, spaces around binary operators, compact calls/indexing/type angles and one statement per line. Empty blocks use `{}`; `else` follows the preceding brace unless a comment intervenes. A comment originally following code on the same line remains inline; standalone comments begin a line. Comments inside delimiters receive continuation indentation. All comment/text spelling is retained except terminal CR characters on comments, which are normalized with LF line endings. Trailing spaces *inside a comment token* remain content. Nonempty output ends in exactly one LF; whitespace-only files become empty. Blank-line preservation and width-based wrapping are not implemented.

Before returning a preview, the formatter relexes/reparses the result and compares the complete normalized non-whitespace token/comment sequence. Unexpected validation failures produce E0699 and no preview. Result construction checks the 1 MiB source limit before appending output; growth past it produces E0600. Tests additionally compare ASTs with source spans removed, exercise idempotence and verify real project execution against originals. These checks cover the current grammar, not arbitrary future extensions or a compiler-correctness proof.

Formatting changes byte offsets and snapshot-local symbol IDs. Obtain fresh inspection before preparing a rename. The formatter does not grant disk-apply authority or solve concurrent editor writes; a future apply layer still needs exact base checks, coordinated transactions and failure recovery. The JSON preview provides the concrete text needed for a reviewable next step.

## Reproducible evidence and remaining work

`python tools/tooling_demo.py` formats separate copies of both data modules, runs `fmt --check` on them, executes original/formatted projects and compares complete outputs. It also captures broken and valid recovery results. Outputs live under ignored `artifacts/tooling-demo/`; originals are checked again and remain untouched.

Regression tests cover malformed UTF-8-aware token ranges, CRLF, incomplete strings/functions, multiple block errors, delimiter ownership, recovery caps, canonical layout, comments/escapes/type punctuation, generated source mutations and independent arithmetic oracles. Golden recovery/format envelopes complement existing syntax/semantic/diagnostic fixtures. Actual runs are recorded in [PROGRESS.md](PROGRESS.md).

LSP stdio transport and UTF-8/UTF-16/UTF-32 negotiation now work experimentally. Actual editor-client pilots, cancellation, incremental CST, error nodes, multi-file diagnostic aggregation, semantic-error recovery, persistent identity, line wrapping, configurable style, disk apply, debugger and package/build/test workflows remain incomplete. This tooling milestone does not satisfy the full [language acceptance gates](ACCEPTANCE.md).

Record declarations, named field construction, qualified annotations and mixed field/index paths use the same verified formatter. Recovery can retain a later valid record after a malformed declaration. Record formatting is fixed-style and does not guarantee one field per line; layout is tested for reparsing, token/comment preservation and idempotence.

Enum declaration payloads, `::` constructors, patterns and exhaustive match blocks use the verified formatter/recovery path. Declaration/pattern commas outside expression continuations now start a new line, braces before `=>` stay on the same line, and variant-ending commas attach to the closing brace. Comments and normalized tokens remain preserved; AST/idempotence/execution regressions cover the new grammar. Broken match recovery remains approximate and untyped.

Package 0.20 adds reversible compiler/editor admission and metadata work controls, host-configurable aggregate limits and independent rejection/repair evidence; [ANALYSIS_LIMITS.md](ANALYSIS_LIMITS.md) defines the bounds and their limits.

Package 0.21 adds a provisional structured typed execution IR query, checked generic instantiation seeds and a reference-only lowering roundtrip. [TYPED_IR.md](TYPED_IR.md) defines the supported scope, source/binding/type/resource evidence and the separate direct-evaluator/backend work.

Package 0.22 adds direct structured IR dispatch/indexed frames with explicit capacity admission, preserved source/control/resource behavior and differential/physical IO observations. [DIRECT_IR.md](DIRECT_IR.md) defines the provisional engine, shared-kernel evidence limits and subsequent target work.
