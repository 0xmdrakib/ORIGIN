# 0018: Explicit named function values and conservative indirect effects

Status: provisional reversible experiment, package 0.17. Permanent closure/capture/memory/effect policy remains an owner decision under founding section 26.

Problem: source functions could call only fixed declarations. Reusable list algorithms required duplicated loops, and a dynamic call extension could silently invalidate closed effect queries or resource-borrow rules.

Alternatives considered:

| Alternative | Benefit | Cost / boundary |
| --- | --- | --- |
| Explicit `fn name`, structural `Fn(...) -> ...` | Source intention is visible; no capture environment; existing generic checking and nominal source identity remain useful | Named binding invocation and explicit generic context may be required |
| Bare declaration names as values | Shorter source | Changes existing value/declaration namespace resolution and diagnostics |
| Capturing anonymous closures now | More concise local transformations | Requires capture classification, resource/authority escape policy, mutable environment lifetime and equality/representation decisions |
| Callback interfaces/traits first | Can express richer callable constraints | Requires coherence, dispatch, generic constraint and effect rules before the simple useful task |

Implement explicit named references first, while retaining the broader rich-reusable-code package. Function values are monomorphic after bounded inference/explicit instantiation. They store source identity in the interpreter without captures; this representation is not a native pointer/ABI commitment. Resources/acquisition envelopes cannot appear anywhere in their signatures. Entry bootstrap, intrinsic and owner-only finalizer references are rejected. Copyable authority is passed explicitly and remains governed by the existing host.

For effects, compare per-value flow analysis with a whole-snapshot address-taken union. Flow analysis could reduce false positives but must soundly handle generic forwarding, mutable locals, returned functions and containers. The first implementation uses the visible conservative union; every indirect caller reaches all address-taken functions. One internal hub shares the union, giving graph storage proportional to nodes/direct calls/indirect sites/unique targets. The report records the approximation explicitly. Later precision work must preserve soundness and provide independent graph oracles.

Actual list helpers and independent CLI/LSP consumers exercise the choice. The initial regression run caught a Windows stack overflow in deeply nested existing named calls after parser/checker branches grew. Splitting reference and indirect-check paths into helpers restored the unchanged regression on the ordinary test stack. Bounds, source truth, checked edits, cleanup and effect coverage remain acceptance requirements for every future callable form. See [FUNCTION_VALUES.md](../FUNCTION_VALUES.md).
