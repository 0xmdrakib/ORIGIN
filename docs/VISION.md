# ORIGIN vision and constitution

Status: confirmed project requirements; design proposals remain explicitly provisional. Established 2026-10-12. ORIGIN is a temporary codename. The complete original directive is preserved in [FOUNDING_PROMPT.md](FOUNDING_PROMPT.md); this document synthesizes it without superseding it.

ORIGIN's mission is to make programs easier for people to express, easier for machines to inspect and modify reliably, and efficient for computers to execute, through one coherent general-purpose language.

For a non-specialist: a developer writes understandable code, while the compiler supplies a precise map of its meaning. An AI assistant can use that map to propose a specific change, and the compiler can check the properties it actually understands before returning a reviewable result. Better tools do not eliminate human judgment or guarantee intended behavior.

For an engineer: human source remains reproducible ground state. Source-aware syntax, typed semantic queries, versioned transformation protocols, and execution representations share explicitly checked relationships. AI-facing metadata should not require production runtime overhead. Semantics must permit eventual efficient representations and controlled low-level operations without making small scripts cumbersome.

## Problems in priority order

1. Machine-assisted changes routinely depend on reconstructing structure from text. Test whether compiler-owned semantics and bounded validated edits reduce mistakes relative to ordinary text edits and existing IDE refactoring.
2. Moving from scripts to production systems often changes languages, runtimes, and concepts. Investigate progressive resource control on a coherent core, rather than promise universal workload coverage.
3. Rich frontend development distributes state, structure, layout, motion, and reliability across many tools. Investigate whether shared semantic structure can improve composition and diagnostics while preserving creative freedom.
4. Productivity, latency, throughput, memory predictability, interoperability, and safety interact. Measure tradeoffs; do not market away the hard cases.

## Ten principles

One coherent language; humans and AI as first-class development participants; simple ordinary programs with room for advanced engineering; performance designed into semantics; reliability designed into semantics and tooling; progressive complexity; architectural independence; measurable engineering; long-term extensibility; explicit preservation of the full vision.

These principles constrain research rather than dictate a predetermined combination of existing language features. A feature earns inclusion by fitting the semantic model and solving a demonstrated problem. Familiar prototype punctuation is not evidence of originality, and implementing the compiler in Rust does not prescribe Rust-like user semantics.

## Candidate innovations

| Candidate | Proposed contribution | Status and discriminating experiment |
| --- | --- | --- |
| A: semantic-native language | Shared source/typed semantic/optimization architecture | Central hypothesis; compare authoritative query/edit interfaces with rust-analyzer and LSP |
| D: trustworthy machine-assisted development | Snapshot-bound transformations with explicit validation evidence | First experiment; scope-sensitive rename works, broader advantage remains unmeasured |
| B: progressive abstraction | Scripts and predictable systems code share a core | Research; compare memory/resource models on the same programs |
| C: semantic-driven frontend | Typed composition, state dependencies, layout and rendering cooperate | Research; build a browser component after core/module experiments |
| E: unified programming model | A smaller abstraction explains several goals together | Open research; no new universal abstraction is claimed |

A plus D receives first priority because a small implementation can falsify important consistency claims before memory management, UI semantics, or a backend becomes costly to change. Most constituent techniques already exist. Potential originality lies in a useful, coherent, measurable combination; no novelty claim is accepted yet.

## Full target envelope

The language should ultimately support scripts, command-line tools, automation and file/data processing; services, HTTP, networking, databases, authentication, background and distributed tasks, streaming and serialization; native applications, precise layouts, controlled memory, concurrent algorithms, OS integration and explicit unsafe/FFI boundaries; numerical and scientific workloads, tensors where justified, AI-runtime integration, parallelism and GPUs; and expressive frontend composition, styling, responsive design, animation, accessibility, internationalization, assets and graphics.

Embedded, robotics, edge, real-time, specialized hardware, and emerging execution environments remain long-term directions. General-purpose usefulness does not require identical APIs or performance across all of them. Packages and interoperability must make incremental adoption possible.

The core research envelope includes functions/closures, modules, algebraic types, pattern matching, inference, generics, trait/interface alternatives, errors, structured concurrency, resources, collections/iterators, functional and object-oriented composition, data-oriented designs, and justified metaprogramming. None is silently dropped because the initial interpreter lacks it.

Security is one concern among several. Distinguish type/memory invariants, effects/resources, application capabilities, OS isolation, and deployment policy. Powerful legitimate operations must have explicit boundaries. A development permission must not silently become a production permission. Optional policy cannot switch off an invariant whose altered semantics are unspecified.

## Evidence and governance

Requirements, hypotheses, proposals, experiment decisions, and deferred ambitions use distinct status labels in [REQUIREMENTS_MATRIX.md](REQUIREMENTS_MATRIX.md). Every substantial revision records alternatives, evidence, consequences, and reversibility in a decision record. Foundational hard-to-reverse commitments require owner approval; isolated reversible experiments are already authorized.

Success will require meaningful developer tasks, better machine-assisted change outcomes, selected competitive workloads, useful reliability checks, expressive UI results, practical interoperability, defensible originality, and a sustainable ecosystem. A working small interpreter is evidence of an engineering start, not evidence that those goals have been achieved.
