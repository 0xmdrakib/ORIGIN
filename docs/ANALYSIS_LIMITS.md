# Compiler and editor admission budgets

Package 0.20 applies reversible input and analysis limits to the development compiler. These limits bound specific work before metadata can amplify a small snapshot. They are engineering controls, with counters and rejection tests, rather than an exact heap, wall-time or OS isolation guarantee.

## Input rules

| Input | Inclusive limit and behavior |
| --- | --- |
| ASCII source identifier / checked rename name | 256 UTF-8 bytes. Lexing rejects a longer name with E0007; rename rejects it with E0404. Keywords remain reserved. |
| Lossless tokens | 262,144 including whitespace, comments and EOF. Shared across the reachable project graph; standalone parsing uses the same total. E0008 reports the available remainder. |
| Normalized module path | 1,024 ASCII bytes, at most 64 components, each at most 255 bytes, and the `.origin` extension. Components use ASCII letters/digits/underscore/dot/hyphen. |
| Portable component | Nonempty, no trailing dot, and no case-insensitive Windows device stem CON/PRN/AUX/NUL/COM1–9/LPT1–9 before the first dot. Existing relative import normalization/containment rules still apply. |
| File URI | 327,680 encoded UTF-8 bytes, checked before decoding and incrementally during encoding. Root paths may contain Unicode. Relative document paths follow the module rules before filesystem probing. |
| Editor document locators | 4 MiB summed over retained path and URI strings. If a new ownership event cannot fit, the session stops with exit status 1 and preserves prior owned buffers. |
| Compound type | 4,096 nodes and depth 32. Source function/closure parameter and result types share one signature node count. Explicit type-argument bundles share a count. Generic decoding and substitution each have a 4,096-node expansion bound. |

Existing source limits remain 1 MiB per file, 4 MiB per reachable project, 64 modules and import depth 32. Editor text/frame and other compiler/runtime limits still apply. The URI limit accommodates encoded absolute roots; it does not authorize a large relative module name. Bundled `std:*` keys retain their sealed special identity.

Strict token overflow rejects the input. Recovery retains a bounded valid prefix, one invalid suffix and EOF; token byte slices still reconstruct the exact source. A completely full valid token stream is accepted by both scanners. Parser recovery and its separate diagnostic cap remain best effort, so a truncated diagnostic list need not retain every individual lexical error.

## Analysis work

`analysis::Limits { identity_units, type_bytes }` defaults to **33,554,432 each**. E0296 rejects analysis admission or metadata charging that would exceed a limit. Limits are inclusive. Trusted Rust hosts can choose different limits with `compile_with_limits`, `semantic::analyze_with_limits`, `project::compile_project_with_limits`, `project::load_with_limits` and `project::load_with_overlays_and_limits`. CLI/LSP use the defaults. Source, rename JSON and editor messages cannot raise these limits. Checked rename recompiles under the original host limits.

Before building type interfaces, an iterative source inventory counts declarations, names, type nodes, expressions, statements, fields, projections and blocks. The identity charge sums inventory nodes multiplied by the widest loaded path-plus-name label plus 32 bytes of overhead. This is a conservative identity work measure, not a count of actual allocated bytes. Its formula is an experimental implementation detail.

Before retaining semantic types, a non-allocating JSON counting writer charges their serialized UTF-8 size: non-builtin symbol value/return types, parameters and type parameters; every typed expression; closure capture types; resource protocol types; and propagation types. Temporary imported symbol caches are charged even when removed from the final model. The finite builtin catalog is excluded. Source interfaces, syntax, lowering and serialization have separate costs; this counter does not claim to measure them or their exact peak allocation. Expanded types are validated before charging, and a rejected compilation never yields a checked `Compilation`.

Successful Rust compilations expose `analysis_budget()` with the limits and used counters. Standalone inspection 0.17 and project inspection 0.14 require the same `analysis_budget` object. Schema shapes enforce nonnegative u64 fields and reject unknown keys; clients independently check used counters against their limits because the local JSON Schema subset cannot express that cross-field relationship. Other semantic/rename families advance to 0.17/0.14 for the narrowed name contract; syntax/recovery advance to 0.15/0.11. Effects 0.7, diagnostics/execution 0.13 and format 0.3 keep their shapes.

## Reproduction and evidence

The package 0.19 snapshot from verified run `run-zxf3zv3t` (source ZIP SHA-256 `6f9f533320666c3de249bcb5e502b017cf009ec2bad25f0cf260efbe9b63ff47`) accepted a virtual module component with 4,096 `a` bytes followed by `.origin`. A 25-function module plus its importer totaled **4,925 source bytes**, while compact project inspection occupied **3,034,853 bytes**, approximately **616.2 times** the source. Repeated qualified type/symbol identities amplified the long path. This observation does not require an OS to create that filename.

`legacy_path_amplification_is_rejected_before_metadata_generation` now rejects that same virtual path with E0501 and bounds the diagnostic path label. Independent checks in `tools/analysis_demo.py` cover CLI limits/counters, compound signatures, lossless invalid-name recovery, Unicode unsaved LSP rejection/repair, checked rename at the 256-byte boundary and unchanged disk text. The per-run `samples/measurements/analysis.json` records an admitted ordinary workload and its counters. The synthetic older reproduction and current ordinary workload are different inputs, not a speed or equal-workload size comparison.

Rust regressions additionally cover exact limit/minus-one admission, project-wide tokens, path/component/depth boundaries, trusted host limits through rename, unused pattern bindings, generated compound types, URI expansion and editor ownership when locator capacity is exhausted. `tools/verify.py` runs these in debug/release and requires fresh independent client outputs before the contract audit.

Larger programs may need deliberately raised work budgets. These limits do not establish universal compiler memory/time bounds, soundness, production sandboxing or a fastest/most-secure result. Future type interning, incremental storage and a typed execution IR retain their own acceptance work; limits remain explicit while those representations evolve.

Package 0.21 additionally charges checked generic call/reference argument seeds retained for IR lowering. The changed counter scope advances inspection/project reports to 0.18/0.15; semantic/rename wires retain 0.17/0.14. [TYPED_IR.md](TYPED_IR.md) describes the separate lowering caps and query.
