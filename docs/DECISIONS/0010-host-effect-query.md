# ADR 0010: conservative transitive host-effect query

Status: **provisional experiment in package 0.10**. No permanent effect type, authority, resource or error decision; founding section 26 remains in force.

## Problem and choice

The host IO API grants authority to an entire execution. Current direct semantic dependencies and dynamic IO traces cannot alone explain, before execution, which helper functions can lead to a read/create attempt. Add a separate checked-snapshot query for three existing host behaviors: buffered print, file read and new-file creation. Reuse resolved function owners, builtin contracts and call targets. Compute a conservative least fixed point through cycles; expose direct explanatory sites, transitive sets, entry reachability and potential grant kinds.

The query never executes code or supplies permission. All syntactic branches count; unused functions do not affect entry requirements. A new wire family, `origin.effects/0.1`, avoids changing existing DTO shapes or source/runtime semantics. CLI and LSP consumers share one implementation and exact source maps. See [EFFECTS.md](../EFFECTS.md).

## Alternatives

| Alternative | Benefit | Cost / reason for staging |
| --- | --- | --- |
| Dynamic trace only | Captures observed attempts and partial physical effects | Misses paths not exercised; retain as complementary evidence |
| Direct sites only | Simple local explanation | Misses helper chains and recursive/cross-file propagation |
| Conservative resolved-call query | Useful pre-execution coverage without new language rules | Over-approximates unreachable branches; chosen experiment |
| Constant/path-sensitive analysis | Can reduce false positives | Requires control/data-flow reasoning and larger validity obligations; deferred |
| Effect types/annotations/handlers | Can express function constraints and polymorphism | Changes type/error/resource interactions; needs separate experiments and owner review before permanent adoption |
| Passed capabilities | Narrows actual authority | Does not by itself summarize static behavior; requires ownership/alias/cleanup design |

Koka's [effect-typing guide](https://koka-lang.github.io/koka/doc/book.html) tracks effects in function types, including broader behaviors and polymorphism. This established design motivates comparison, not a claim that ORIGIN's closed query implements that system. The fixed-point worklist is established compiler technique described in [Cornell's data-flow material](https://www.cs.cornell.edu/courses/cs6120/2020fa/lesson/4/); it is not a novelty claim.

## Costs, evidence and reversibility

Only three bits propagate backward through deduplicated direct edges, avoiding recursive graph traversal or all-pairs transitive-path output. Ordered maps, source snapshots and call-site metadata still consume memory/time. No benchmark claim is made. Independent generated reachability tests, long chains, module cycles, source spans, renames and actual CLI/LSP clients validate the supported behavior; they do not prove general effect soundness.

Empty sets omit traps, divergence, allocation and local state, so they cannot label a function mathematically pure or total. Static potential operations and actual grants/OS isolation remain distinct. Future closures, function values, dispatch, handlers and FFI must explicitly extend the coverage contract before being supported by this query. Compiler-owned source/model invariants remain authoritative.

The analysis module, two CLI commands, one LSP extension and one new schema can be replaced without changing source programs or runtime grants. Next compare propagation ergonomics, generic result abstraction and narrower capability/resource models on the real file task; add contracts only with specified enforcement and failure behavior. Full-language [acceptance gates](../ACCEPTANCE.md) remain incomplete.
