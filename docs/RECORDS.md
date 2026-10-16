# Experimental nominal records

Implemented in package 0.6.0. These rules specify the current experiment; they do not commit ORIGIN to permanent nominal typing, copying, layout or resource semantics. See [ADR 0006](DECISIONS/0006-nominal-records.md).

```origin
record Product {
    sku: Text,
    price: Int,
    quantity: Int,
}

let original = Product(sku: "pen", price: 25, quantity: 10);
var sold = original;
sold.quantity = sold.quantity - 3;
assert(original.quantity == 10);
assert(sold.quantity == 7);
print(sold.price * sold.quantity);
```

## Definitions, types and construction

Records are top-level declarations with explicitly typed named fields. The body accepts comma-separated fields and an optional trailing comma, without a declaration semicolon. Empty records are allowed. A record has at most 1,024 fields; duplicate fields are rejected. Record names share the module function/import/intrinsic namespace and cannot use primitive type names. Each record owns a separate field namespace. Fields may have the same name as fields in other records or as unrelated locals/functions.

Types may refer to a local record as `Product`, an imported record as `models.Product`, or recursively compose them with `List<T>`. All reachable record headers are collected before field/function signatures are resolved, then all bodies are checked. Forward and mutually recursive definitions, including cyclic module imports, are supported. Types retain finite declaration IDs rather than recursively expanding record bodies. A recursive type need not have a constructible finite value: there are no nulls or implicit defaults.

Identity is nominal: two declarations with the same field names/types remain different types. Multiple aliases for the same declaration refer to the same type. Record identity is snapshot-local, based on the declaration's file and UTF-8 byte offset; a new snapshot can change the ID. Canonical display names identify the defining module, independently of the caller's chosen alias.

Construction uses `Product(sku: "pen", price: 25, quantity: 10)`. Every declared field must appear exactly once; unknown, duplicate, missing or mistyped fields are rejected. Initializers can appear in any order and evaluate once, left to right in source order. Empty `Empty()` constructs an empty record. `Product(1, 2, 3)` is invalid; named arguments are not supported for ordinary functions. Empty List literals use their field's expected type.

## Values, reads and updates

Record and List values have independent copy semantics. Field reads work on variables, constructor results, function results and indexed elements. Mixed paths such as `warehouse.products[0].quantity` can be read and assigned. An assignment requires a mutable `var` root and an exactly matching replacement type; `let` and parameter roots remain immutable. Fields have no individual mutability declaration.

For updates, the interpreter resolves the root/path in order, checks each index before evaluating later indices or the RHS, evaluates the RHS once, then checks every ancestor's new weight and value depth before mutation. Read-only paths can borrow internal storage without cloning unused ancestors. Copies that escape a read remain independent. No user-visible references or shared mutation are introduced.

Matching record values support structural field equality when their whole type graph is comparable. Print and `to_text` also require the whole reachable type graph to exclude Unit. This rule applies even to empty Lists that could eventually contain a record with Unit fields. Graph checking tracks visited record IDs and terminates on cycles. Output renders fields in sorted name order, e.g. `{price: 25, quantity: 7, sku: "pen"}`. Nested Text is JSON-escaped; type names are not rendered. This is diagnostic value formatting, not JSON serialization or a stable external data format.

Existing development bounds remain: 10,000 interpreter steps, evaluation depth 96, Text/output 1 MiB, List length 65,536 and cumulative value-work 64 MiB. Each record/List container has at most 4 MiB recursive logical weight. A record weighs 32 plus its private runtime type-key UTF-8 length plus each field-name length and child weight. A value may contain at most 64 nested record/List containers, independently of the 32 nested List type constructors and source-expression limits. Recursive values grown in loops and through field/index updates are checked. Cached container weights are preflighted and updated along mutation paths; depth is computed from the bounded value. These limits are host-protection heuristics, not a global memory quota or security sandbox.

## Inspection, editing and diagnostics

Syntax wire 0.6 adds `program.records`, Named type annotations, constructor/field expressions and assignment projection paths. Checked semantic wire 0.6 and project-semantic 0.3 add finite `Record {id, name}` types, `record`/`field` symbols, record descriptors containing ordered field IDs, record-owned scopes and `type`/`construct`/`initialize` references. Project aliases in annotations are also module references. Every project reference is resolved against the complete reachable graph.

Record and field renames use the compiler's resolved references, including type annotations, constructor names, initializer labels and read/write projections. Validation maps every declaration ID through the source patch, then compares nominal types, function signatures, record membership/order and reference bindings. It handles earlier edits shifting later type IDs. Exact-source staleness, collisions and reserved names are rejected. Previews do not write source files or prove arbitrary behavioral equivalence. Renaming a field intentionally changes its rendered label; renaming a type leaves rendering unchanged in this experiment.

| Code | Current meaning |
| --- | --- |
| E0220 | Unknown record type in an annotation/signature |
| E0221 | Unknown record field |
| E0222 | Duplicate field declaration/initializer |
| E0223 | Missing constructor fields |
| E0224 | Positional arguments to a nonempty record, or named fields on a function |
| E0225 | Field access on a non-record |
| E0226 | Record field limit exceeded |
| E0317 | Runtime record/List value nesting limit exceeded |

Existing E0201 name conflicts, E0203 type mismatches, E0210 immutable writes and E0312 container weight limits also apply. Strict compilation reports the first error; syntax recovery can retain later record outlines, but never supplies checked execution.

## Executable evidence and limits

`examples/records/` implements a three-file inventory program: parse embedded product text, sell stock in a copied List of records, retain the original warehouse and compute totals 730 and 655. It has no file IO and uses assertions/terminating integer parsing, not recoverable user errors or a full CSV parser. `python tools/records_demo.py` exercises actual CLI inspection and separate type/field rename requests, saves copied projects under `artifacts/records-demo/` and verifies the appropriate output changes without modifying originals.

`tests/records.rs` covers nominal/module identity, recursive types, copy updates, evaluation order, graph printability, metadata/ranges, rename/staleness/collisions, field/value bounds, a 2,000-record cyclic graph, generated inventory totals and source mutation recovery/formatting. These finite tests do not prove soundness or production readiness. There are no methods, inheritance, defaults, optional fields, layout/ABI control, JSON serialization, resource ownership or persistent type identity. Errors and practical IO remain separate incomplete core requirements.

## Interaction with enums in 0.7

Record fields may contain nominal enums and enum payloads may contain records. Both participate in finite recursive type graphs, graph printability, copied values, ancestor update bounds and the joint 64-container value-depth limit. Current generic-aware wire revisions are in [GENERICS.md](GENERICS.md); the historical 0.6 additions above remain part of those shapes. See [ENUMS_AND_ERRORS.md](ENUMS_AND_ERRORS.md).

Package 0.11 adds source-owned generic records/enums/functions, scoped parameter navigation and checked edits under these existing rules; see [GENERICS.md](GENERICS.md).
