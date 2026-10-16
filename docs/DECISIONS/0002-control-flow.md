# ADR 0002: lexical control flow and explicit scalar mutation

Date: 2026-10-12. Status: accepted for experimental ORIGIN 0.2, not a permanent language commitment. The full-language objective remains active; see ACCEPTANCE.

## Problem and alternatives

The initial linear subset could execute arithmetic/function demonstrations but could not express ordinary conditional or iterative algorithms. Module tooling alone would not fix this general-purpose capability gap. Alternatives were an expression-only functional core with pattern matching/recursion, immediate rich collections and iterators, or conventional structured conditional/loop statements with explicit local mutation.

The first alternative needs a larger type/data design before many real tasks become ergonomic; the second risks adding data ownership rules without a resource model. A narrow structured-flow experiment fits current scalar value semantics and lets actual algorithms exercise function returns, state, scoping and semantic editing immediately. Module work stays next in the roadmap, rather than being abandoned.

## Experimental decision

Keep immutable `let`; introduce explicit `var` bindings and type-preserving assignment. Parameters stay immutable. Add block scopes, if/else/else-if, while, break/continue, short-circuit Boolean operations and checked remainder. Shadowing an active enclosing binding remains forbidden; disjoint scopes may reuse names. Script bindings and function scopes are siblings, preventing implicit script capture.

The checker tracks possible fallthrough, return, break and continue exits separately. Branch exits are unioned; loop exits are consumed by the nearest loop. Loops conservatively may run zero times. This rejects missing returns without claiming termination or a full control-flow theorem. A guaranteed exit makes following statements unreachable. Every branch/body is type checked whether or not execution selects it.

The interpreter uses matching scoped frames and explicit flow propagation, recreating loop locals and cleaning them up after continue/break/return. One depth counter bounds expression, statement, block, recursive function and else-if execution together. Empty loops consume fuel via condition evaluation.

Semantic wire 0.2 adds explicit scope hierarchy, mutable flags, lexical reference scopes and write dependencies. AST/other envelope revisions are bumped consistently. Old 0.1 rename requests are rejected. Rename follows declaration identity through reads and writes and keeps the existing exact-source precondition/reparse/type/binding validation.

## Costs, validation and reversibility

Costs: more parser/checker/runtime interactions, conservative rejection of some non-fallthrough loops, no nested shadowing, no closure captures or heap aliasing model. Added keyword and precedence rules are a breaking experimental revision. Value-level mutation does not settle ownership of future data structures or concurrent shared memory.

Validation includes factorial/GCD/primality/filtering programs; selected-branch and short-circuit effects; nested loop exits and function returns; lexical lifetimes; all-path return/unreachable errors; assignment/type/condition errors; structured semantic scope/write inspection; source-preserving rename in nested/disjoint scopes; and bounded parser/interpreter recursion. Independent generated oracles cover primality and GCD. Actual executed results are recorded in PROGRESS.

The change is reversible at syntax/checker/runtime boundaries. Before another execution backend is adopted, carry these programs into the backend-equivalence corpus. Production memory, error, effect, type foundation and UI/backend commitments remain undecided.
