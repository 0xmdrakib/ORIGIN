# 0020: Native list loops with explicit callback contracts and measurements

Status: provisional implementation experiment, package 0.19. Public Fn/capture/copy rules remain experimental; this does not settle ORIGIN's native backend, ABI, allocation or production cost model.

Problem: source map/filter built output with repeated push/copy, rebuilding earlier prefixes. The helper could consume quadratic logical work for a fixed-size element task. Replacing it without explicit callback metadata could silently lose effect coverage or resource cleanup.

| Alternative | Benefit | Cost / next evidence |
| --- | --- | --- |
| Keep source loops as the only implementation | Small trusted engine and transparent behavior | Repeated prefix copies and source loop overhead |
| Closed private native loops behind checked source signatures | Direct bounded output assembly; existing callers/generic/closure rules remain useful | Trusted intrinsic typing/dispatch, alias/order/cleanup and cost regressions required |
| Optimize source loops through a typed execution IR | General optimization and eventual backend foundation | Requires the IR/source-map/equivalence package before this particular improvement |
| Expose mutable builders/owned iteration now | More reusable low-copy application algorithms | New ownership/escape/lifetime/cancellation rules and broader source API design |

Choose private native loops now and preserve the original source implementation for comparisons. Retain the full IR/builders/iterator packages. Move owned temporary elements where unobservable, copy predicate inputs, and retain per-invocation immutable capture frames. Share normal callable invocation boundaries, check output limits incrementally and charge iteration fuel. Existing authority and resource protocols remain.

Describe callback argument indexes and structural callable/result rules in compiler metadata. Add callback source references and distinguish native dispatch in effect sites; both direct value and intrinsic callback dispatch reach the existing conservative union. Independently interpret descriptors against source headers and verify actual host-effect propagation.

Expose execution measurements with explicit scope and preserve failed-run counters. Logical work/depth are not physical memory/CPU evidence. Release samples compare correctness-matched fixed-size tasks, preserve raw timing/counter/environment/binary/source evidence and impose no timing pass threshold. The gate archives verified source bytes and hashes release binaries for later reproduction. See [NATIVE_LISTS_AND_METRICS.md](../NATIVE_LISTS_AND_METRICS.md).
