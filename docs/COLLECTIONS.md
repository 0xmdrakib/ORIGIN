# Experimental lists, text operations and intrinsic contracts 0.4

Introduced in package 0.4.0; record interactions were introduced in 0.6.0 and enum interactions in 0.7.0. This is a reversible value-data experiment, not a permanent ownership, generic type, error/effect or standard-library foundation. The full-language acceptance gates remain active.

## Types and values

`List<T>` is an ordered, homogeneous, dynamically sized value. `T` can be Int, Bool, Text, Unit, a record or another List, with at most 32 List layers. This is one built-in type constructor, not user-defined generics, inference variables, traits or subtyping. There are no implicit conversions.

```origin
let numbers = [3, 1, 2,];
var matrix: List<List<Int>> = [[], [1, 2]];
matrix[0] = push(matrix[0], 7);
matrix[1][0] = 9;
print(matrix); // [[7], [9, 2]]
```

List literals allow an optional trailing comma. An empty list needs an element type from an annotation, function argument/return signature, assignment target, or another inferable element. `push([], 1)` infers List<Int>; `[[], [1]]` infers List<List<Int>>. `let xs = [];` and `len([])` cannot determine an element type and are rejected. Type hints only supply context: every element/operand/call is still checked once, including skipped branches. No hint is an independent validation result.

Assignment, function arguments/returns and stored list copies have value semantics. Mutating a copied list never changes the original, including nested lists. Function parameters and `let` remain immutable. `var` permits whole-value assignment or a mixed path of record fields/list indices while preserving the exact target type. Text indexing is read-only; Text has no indexed assignment. Lists may hold Unit, but lists containing Unit are neither printable nor equality-comparable, including empty lists whose declared element type is Unit.

`a + b` concatenates lists of the same type into a value. Equality/inequality are structural for matching types whose elements recursively support equality. Ordering comparisons remain Int-only. Conditions still require Bool; a list has no truthiness.

## Indexing and evaluation order

`value[index]` binds more tightly than unary/binary operations and works on names, literals, parenthesized values, calls and nested indexing. Index types must be Int. Negative and out-of-bounds indices produce E0310; there is no unchecked access or negative-from-end convention. For Text, indices count Unicode scalar values, not bytes, grapheme clusters or display columns. Text is not normalized.

List elements and call arguments evaluate left to right once. A read evaluates its collection before its index. Indexed assignment evaluates the root and each index in order, checking each bound before moving to the next index, then evaluates the right-hand value, preflights ancestor sizes and updates the selected value. An invalid earlier index prevents later index/RHS evaluation. Existing buffered-output semantics still discard output on failure.

Read-only named list paths and length queries can borrow internal interpreter storage during evaluation to avoid cloning unobserved ancestors. A final value copied into a binding/argument/result remains an independent language value. This internal optimization does not expose language references, aliasing or shared mutation. Deep copies are still used for owned list values; production representation/performance is open.

## Closed intrinsic set

These names are reserved by semantic lookup, like `print`: functions, parameters, locals and module aliases cannot shadow them. They remain ordinary identifier tokens. All arguments are statically checked; runtime failures are compiler-style diagnostics, not recoverable user error values.

| Operation | Type relationship | Behavior |
| --- | --- | --- |
| `print(value)` | Printable value → Unit | Scalar text stays raw; lists use brackets/commas and quoted JSON-escaped nested text |
| `to_text(value)` | Printable value → Text | Same deterministic rendering without output |
| `len(value)` | Text or List<T> → Int | Unicode scalar count or outer list element count |
| `push(list, value)` | List<T>, T → List<T> | Appends to a value; the input remains unchanged |
| `slice(value, start, end)` | Text/List<T>, Int, Int → same type as first argument | Half-open range with `0 <= start <= end <= length`; empty ranges allowed |
| `range(start, end)` | Int, Int → List<Int> | Ascending half-open integers; start >= end produces an empty list |
| `split(text, delimiter)` | Text, Text → List<Text> | Nonempty delimiter; preserves empty leading/trailing/consecutive pieces |
| `join(parts, separator)` | List<Text>, Text → Text | Inserts the separator between elements; empty input produces empty text |
| `trim(text)` | Text → Text | Removes leading/trailing Unicode whitespace using the host Rust tables |
| `parse_int(text)` | Text → Int | ASCII decimal with optional sign; no whitespace/underscores/radix prefixes; checked signed-64-bit range |
| `assert(condition)` | Bool → Unit | False produces E0316; useful for executable examples, not a language test runner |

`slice` invalid ordering/end bounds use E0311; negative indices E0310; empty split delimiter E0314; invalid/overflowing decimal E0315. No IO, host environment, network or filesystem authority is introduced. Production user error propagation/recovery and Unicode-version policy remain undecided.

## Recoverable decimal input

Import `"std:number"` to parse user input with `parse_decimal(text)`. It returns `std:result.Result<Int, ParseError>`. It trims surrounding Unicode whitespace, accepts an optional ASCII sign followed by ASCII digits, and checks the full signed 64-bit range.

| Error | Meaning |
| --- | --- |
| `Empty` | The trimmed input is empty. |
| `Invalid { position }` | A digit was expected. Positions start at zero in the trimmed text and count Unicode scalars. A sign alone reports position 1. |
| `Overflow` | The next digit would exceed the signed integer range. |

Parsing returns the first error encountered from left to right. Callers can match the result to continue processing, or use `?` in a function returning the same error type. The [latency report](../examples/latency-report/report.origin) shows how to handle a malformed row.

## Development execution limits

Keep the existing source, graph, syntax depth, 10,000-step, combined evaluation depth 96, Text 1 MiB and output 1 MiB limits. Add type nesting 32, 65,536 elements per list and 4 MiB logical weight per list, including all nested values. Logical weight is 32 units per scalar/list node plus UTF-8 Text payload bytes, recursively; it is an implementation cost estimate, not an exact allocator-byte metric.

A 64 MiB cumulative value-work budget charges value copies/materialization and selected linear text/collection operations. Named path/length reads avoid copying whole lists. Indexed updates preflight every ancestor's new weight before mutation; range, join, concatenation and formatting check result sizes before large output allocation. E0312 reports list limits and E0313 the cumulative work budget. These are bounded interpreter protections, not a compiler/OS sandbox, real-time guarantee or total memory proof. Parser/AST/protocol allocations are outside this value-work accounting.

The interpreter's list weight cache is private derived metadata and is updated along the changed ancestor path. It is neither a semantic identity nor an independently editable source of truth. Tests cover both value behavior and the limits, including growth inside nested lists.

## Semantic protocol and compatibility

Current syntax wire is 0.7; semantic/inspection/diagnostics/execution/rename families are 0.8, project families 0.5 and recovery/format 0.3. Old request revisions are rejected. Scalars still serialize as `"Int"`, `"Bool"`, `"Text"`, `"Unit"`; a list type is recursively `{"List": element_type}`. Expression types and all user declaration/signature types are concrete.

Symbols add nullable `builtin`. `ty` remains the concrete value/function result type for every user declaration; it is nullable only for argument-dependent intrinsic results such as push/slice. `parameters` contains concrete types for fixed signatures, and is null for intrinsic relationship signatures. Each builtin's non-null contract contains `intrinsic`, positional `parameters` rules and a `result` rule:

- `{"kind":"exact","value":TYPE}` requires/returns the given concrete type.
- `{"kind":"printable"}` accepts scalar Int/Bool/Text or recursively printable lists.
- `{"kind":"collection"}` accepts Text or List; `{"kind":"list"}` accepts any concrete List type.
- `{"kind":"argument","value":N}` returns argument N's type.
- `{"kind":"element","value":N}` requires argument N's List element type.

These are closed intrinsic type relationships, not the future user contract/effect language. Typed expression records expose the instantiated concrete result at each call. Builtin IDs are `builtin:<name>` with shared prelude scope; project models repeat these shared declarations. Indexed assignments retain a write reference to the root and read/call references inside indices/RHS; this is not field-sensitive alias or effect analysis.

The lossless lexer keeps a `>=` token even in `List<Int>=[]`; the parser splits it privately when closing a type annotation. Source AST names/byte spans and project rename mapping remain exact. Import interfaces are built once per module and shared across aliases; only used qualified calls materialize checker lookup entries. All reachable module bodies are still checked, regardless of use.

## Executable evidence and remaining work

Run `origin project-run examples/data/main.origin`. The two-file program splits/normalizes/parses comma-separated signed integers, sorts a copy by insertion sort, filters positives, sums and formats a summary. Its assertions check both sorted output and original-value preservation. The input is embedded text; this is not yet file/network processing or a CSV dialect implementation.

Collection tests include 240 generated sort/sum cases against host algorithms and 300 nested update/copy cases against independent host vectors, plus context/type/bounds/order/Unicode/mutation/rename/limit regressions. Existing scalar/control-flow/module/CLI suites remain applicable. Actual executed results are recorded in PROGRESS, not inferred from the existence of tests.

Records, enums, exhaustive flat patterns and user-defined recoverable errors are implemented experimentally. Richer patterns, maps/sets/iterators, closures/user generics, built-in error propagation/cleanup, real IO, allocation/borrowing/resource rules, native lowering and production library/package APIs remain required work. This experiment helps test those decisions without declaring them settled.

## Interaction with records in 0.6

[Nominal records](RECORDS.md) extend the copied-value model, contextual empty literals, print/equality type-graph checks and projection paths. List/record containers share a runtime value nesting limit of 64 and a per-container weight limit of 4 MiB; the 32-layer List type-syntax bound remains separate. Record weight also includes type-key and field-name UTF-8 bytes. Recursive type graphs retain finite IDs. Checked mutation preflights weight and depth before updating ancestor caches.

In 0.7, Lists also contain nominal enum values. The joint 64-container depth bound and graph printability include all enum variants/payloads. Match establishes a variant and introduces immutable copied payload bindings; direct enum field access is rejected. See [ENUMS_AND_ERRORS.md](ENUMS_AND_ERRORS.md).
