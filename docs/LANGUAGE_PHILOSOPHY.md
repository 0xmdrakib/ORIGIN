# Language philosophy

Status: confirmed design criteria; the prototype specification is experimental.

Meaning comes before surface syntax. Define evaluation order, binding, types, integer behavior, errors, effects, resources, and observable behavior before adding notation. Familiar notation is permitted for reversible experiments and carries no final aesthetic commitment.

Ordinary programs should expose only necessary complexity. Inferred local types and single-file execution are useful starting points. Stronger contracts, representation controls, explicit resource lifetimes, and capabilities should add precision without changing the meaning of ordinary expressions. Whether this can remain teachable is an empirical question.

Humans can author and edit normal text. Machines can also author text and ask the compiler for semantic information. Neither may maintain a hidden competing program. The compiler's typed view is derived from an exact source snapshot; structured edits are proposals against that snapshot, with explicit validation limits. Natural-language intent is context, not a machine-enforceable contract.

Expose what is known and what is unknown. A call dependency is not proof of full behavioral impact. Type checking is not proof of intended behavior. Rename validation is not general equivalence checking. Diagnostics should tell both people and tools what failed, where, and what a useful next action is.

Performance requires attention to representation, allocation, dispatch, specialization, effects, and backend lowering. It does not justify changing observable results between debug, script, and optimized modes. Proposals for faster modes must specify the same semantics or explicitly describe a different feature. Overflow is checked in the experiment; release builds cannot silently wrap it.

Memory safety and resource correctness deserve explicit rules. Borrowing, regions, ARC, and tracing GC all transfer costs between the programmer, compiler, and runtime. Rust's host memory management establishes none of ORIGIN's eventual resource semantics. A hybrid must specify escaping values, cycles, destruction, concurrency, and FFI, rather than hide them behind a mode switch.

Frontend structure, state, interaction and rendering must fit the same types, modules, effects and resources as other domains. Use browser standards where suitable, keep styling and renderer choices open, and allow custom graphics. Compile-time accessibility and token checks can help; visual quality still needs runtime tests and human judgment.

Prefer composable mechanisms over unrelated features. Algebraic types and pattern matching may model states and errors; generic functions may serve both domain logic and UI composition; capabilities may describe authority at IO boundaries. These are candidates requiring interaction tests, not approved features.

Tooling is part of the product. Consistent run/check/format/test/build workflows, reproducible dependencies, source navigation, semantic inspection, documentation, profiling and debugging determine whether a language is usable. Build the smallest complete tool at each stage, and record missing capabilities plainly.

Every proposed feature should answer: which user problem, why a core feature rather than a library/tool, what semantic interactions, what complexity and implementation cost, what runtime cost, what measurable success, and how to reverse it. Keep requirements visible even when their implementation is deferred.
