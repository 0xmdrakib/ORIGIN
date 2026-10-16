# Experimental language specification 0.25

Package 0.29 changes host adapters and report compatibility, without adding source syntax: [bounded virtual IO](VIRTUAL_IO.md) shares the existing authority/resource API. Execution/diagnostics advance to0.17 and tests to0.2; the complete current 28-operation Wasm/browser and full frontend requirements remain separate.

Status: normative only for this prototype's documented subset. Not an owner-approved permanent ORIGIN specification. This experiment establishes no production memory, effect, exception, ABI or concurrency semantics.

Package 0.26 retains this 0.25 source syntax and semantics. Its separate [checked disk transaction tooling](DISK_TRANSACTIONS.md) adds no language grammar; the exact full-gate report/source archive establishes that integration's verification status.

## Lexical rules

Source is UTF-8. Whitespace consists of ASCII space, tab, CR and LF. `//` comments extend to LF or EOF. Identifiers match `[A-Za-z_][A-Za-z0-9_]*`, excluding `import`, `as`, `record`, `enum`, `opaque`, `resource`, `using`, `match`, `fn`, `let`, `var`, `if`, `else`, `while`, `for`, `in`, `break`, `continue`, `return`, `true`, `false`. Unicode is supported in text and comments; Unicode identifiers and normalization policy are deferred.

Integer literals contain decimal digits only and range from 0 through 9223372036854775807. Leading zeroes are decimal. Negative integers use unary minus. The minimum Int can be expressed as `-9223372036854775807 - 1`; the literal `9223372036854775808`, even after `-`, is rejected. Text literals use JSON string escapes and decode to Unicode text. No interpolation or raw multiline literals exists.

Token ranges include whitespace/comments and exactly partition successful input, with a zero-width EOF. Span endpoints are half-open UTF-8 byte offsets. Human diagnostics give one-based line and Unicode scalar column; CRLF is one line break. Columns are not grapheme/display widths or LSP UTF-16 positions.

## Grammar

```ebnf
program   = { import | record | enum | opaque | resource | function | statement } ;
opaque    = "opaque" identifier ";" ;
resource  = "resource" identifier ";" ;
import    = "import" text "as" identifier ";" ;
record    = "record" identifier [ type_parameters ] "{" [ field { "," field } [ "," ] ] "}" ;
field     = identifier ":" type ;
enum      = "enum" identifier [ type_parameters ] "{" variant { "," variant } [ "," ] "}" ;
variant   = identifier [ "{" [ field { "," field } [ "," ] ] "}" ] ;
function  = "fn" identifier [ type_parameters ] "(" [ parameter { "," parameter } ] ")"
            [ "->" type ] block ;
parameter = identifier ":" type ;
type      = "Int" | "Bool" | "Text" | "Unit" | "List" "<" type ">"
          | "Fn" "(" [ type { "," type } ] ")" "->" type
          | [ identifier "." ] identifier [ type_arguments ] ;
type_parameters = "<" identifier { "," identifier } ">" ;
type_arguments = "<" type { "," type } ">" ;
explicit_types = "::" type_arguments ;
block     = "{" { statement } "}" ;
statement = "using" identifier "=" expression block "else" identifier block
          | ("let" | "var") identifier [ ":" type ] "=" expression ";"
          | assignment_target "=" expression ";"
          | "if" expression block [ "else" (block | conditional) ]
          | "match" expression "{" { match_arm [ "," ] } "}"
          | "while" expression block
          | "for" identifier "in" expression block
          | "break" ";" | "continue" ";"
          | "return" [ expression ] ";"
          | block | expression ";" ;
conditional = "if" expression block [ "else" (block | conditional) ] ;
assignment_target = (identifier | "(" assignment_target ")")
                    { "[" expression "]" | "." identifier } ;
expression = logical_or ;
logical_or = logical_and { "||" logical_and } ;
logical_and = equality { "&&" equality } ;
equality   = comparison { ("==" | "!=") comparison } ;
comparison = addition { ("<" | "<=" | ">" | ">=") addition } ;
addition   = product { ("+" | "-") product } ;
product    = unary { ("*" | "/" | "%") unary } ;
unary      = ("-" | "!") unary | postfix ;
postfix    = primary { "[" expression "]" | "." identifier | "?" } ;
primary    = integer | text | "true" | "false" | identifier | closure
           | "fn" [ identifier "." ] identifier [ explicit_types ]
           | "[" [ expression { "," expression } [ "," ] ] "]"
           | [ identifier "." ] identifier [ explicit_types ] "(" [ expression { "," expression } ] ")"
           | [ identifier "." ] identifier [ explicit_types ] "(" initializer { "," initializer } [ "," ] ")"
           | [ identifier "." ] identifier [ explicit_types ] "::" identifier
             "(" [ initializer { "," initializer } [ "," ] ] ")"
           | "(" expression ")" ;
closure = "fn" "[" [ identifier { "," identifier } [ "," ] ] "]"
          "(" [ parameter { "," parameter } [ "," ] ] ")" [ "->" type ] block ;
initializer = identifier ":" expression ;
match_arm = [ identifier "." ] identifier "::" identifier
            [ "{" [ pattern_field { "," pattern_field } [ "," ] ] "}" ] "=>" block ;
pattern_field = identifier ":" identifier ;
```

List literals, record fields and named constructors allow trailing commas; function parameters/arguments do not. Empty records use the zero-argument call form. `alias.member(...)` with a simple name qualifier is a module call/constructor; other dot expressions select fields. Methods, nested declarations, assignment expressions, floats, trait bounds, guards and nested patterns are absent. Named function values, explicit immutable closures and structural Fn types follow [FUNCTION_VALUES.md](FUNCTION_VALUES.md) and [CLOSURES.md](CLOSURES.md). Modules expose functions and record/enum types; see MODULES.md. Compound assignment is not implemented. List/Text for iteration follows [ITERATION.md](ITERATION.md). Equality/comparison chains are left associative binary operations, not mathematical chains; e.g. `1 < 2 < 3` is rejected when Bool is compared with Int.

## Static semantics

`Int` is a signed 64-bit integer, `Bool` has true/false, `Text` is Unicode text, and `Unit` is a no-result value. There are no implicit conversions or null values. `let` bindings are immutable; `var` explicitly permits later assignment of the same type. Both infer their type from the initializer; an annotation must match exactly. Parameters are immutable. Unit can be bound or passed to a Unit parameter, but cannot be printed or compared. List<T> adds homogeneous nested value data with contextual empty-list inference, copy isolation and checked indexing. Mutable roots allow type-preserving indexed List updates; Text indexed writes are forbidden. Production allocation, aliasing and resource ownership remain undecided; the value-copy experiment is specified in [COLLECTIONS.md](COLLECTIONS.md).

Record, enum and function names share a file-level namespace with the closed intrinsic set (`print`, `len`, `push`, `slice`, `range`, `split`, `join`, `trim`, `parse_int`, `to_text`, `assert`) and import aliases. Compiler-owned `_origin_*` function names are additionally reserved; their private contracts are available only in the corresponding sealed standard module. A project import exposes the target file's functions and record/enum types through an explicit alias; aliases cannot be shadowed. Single-file `compile` and run/check/inspect reject imports; use the explicit project commands. Functions can call functions declared later or themselves. Script bindings are visible in source order to later script expressions. Script and function scopes are siblings under the module scope, so functions do not capture script bindings. Each braced nested block has a child scope; its bindings disappear on exit. Loop-body bindings are recreated on every iteration. An inner block can read or assign an enclosing binding. Duplicate names or shadowing an active enclosing binding/function/builtin are rejected; equal names in disjoint sibling or function scopes are allowed. An initializer cannot refer to its own binding. Named function values and explicitly captured immutable closures are supported; named function declarations do not implicitly capture script/local bindings.

Parameters require type annotations. An omitted result type means Unit, not inferred return type. Every possible fallthrough path in a non-Unit function must return the declared type. Both branches of an if/else may establish this; an if without else cannot. Loops are conservative and may run zero times, even with a literal true condition, so a return only inside a loop does not satisfy this check. Unit functions may fall through or `return;`. Return outside a function and unreachable statements after a guaranteed return, break, continue, or combination of branch exits are rejected. Return, break, continue, and fallthrough are distinct flow outcomes. Uncalled functions and unselected branches are still checked.

`+`, `-`, `*`, `/`, `%` take two Ints and return Int. Text plus Text and matching List<T> plus List<T> concatenate values. `-value` requires Int; `!value`, `&&`, and `||` require Bool. If and while conditions require Bool; there is no numeric truthiness. Equality/inequality take matching Int, Bool, Text or recursively comparable List/record/enum operands and return Bool. Lists containing Unit are not comparable or printable. Relational comparisons take two Ints and return Bool. Other combinations are rejected. Calls require the exact declared argument count and types. `print` takes one printable scalar/List/record/enum value and returns Unit. The closed intrinsic type relationships are in COLLECTIONS; their ad hoc relationships remain distinct from user-defined generic declarations and contracts. Break and continue require a lexically enclosing loop in the same function.

## Dynamic semantics

Function, record and enum declarations have no execution-time side effects. Remaining top-level statements execute in original source order. Operands and arguments evaluate left to right, once each, except short-circuit `&&` skips its right operand when the left is false and `||` skips it when the left is true. An if executes only the selected branch. A while reevaluates its condition before each iteration. A for evaluates List/Text once into an owned snapshot and binds each element/Unicode scalar in source order, with a fresh immutable body binding. Break exits the innermost loop; continue advances to the next while condition or for element. Return propagates through nested blocks and loops to the current function. Scope frames are discarded on every exit path. Assignment evaluates its right-hand value before updating the existing binding. Calls create fresh local frames. Discarded expression values are allowed. Text, List, record and enum values have independent value semantics. Owned copies are independent, while read-only named list paths/length may borrow interpreter storage internally. Indexed assignments check each path index before evaluating the next one and the RHS, then preflight every ancestor size before mutation.

All Int arithmetic is checked in both debug and release builds. Overflow and division/remainder by zero produce structured runtime diagnostics. Integer division truncates toward zero; the remainder has the dividend's sign. Minimum Int divided or reduced modulo -1 produces a checked overflow diagnostic. Bool prints lowercase `true`/`false`; integers print decimal; text prints decoded content. Nested Text is JSON-quoted/escaped; Lists render brackets and records render sorted named fields in braces. Each print appends a newline to command output. The runner buffers output and returns it only on success; runtime failure publishes no partial output.

Prototype limits: source is at most 1 MiB through the public parse/compile pipeline; parser nesting and expression-tree depth are bounded at 128, and statement nesting at 64. Combined expression/statement/block evaluation depth is 96, including recursive else-if and function calls. Evaluation uses at most 10,000 expression/statement steps; even an empty infinite loop consumes fuel through condition evaluation. Any concatenated Text and total output are at most 1 MiB. Type nesting is at most 32; each List has at most 65,536 elements; each List/record/enum container has at most 4 MiB recursive logical weight and value nesting 64, with a 64 MiB cumulative value-work budget. Unicode text operations use scalar positions. Detailed weight/work semantics are in COLLECTIONS. These are development implementation limits and do not constitute a global memory or time quota. CLI source reads stop after 1 MiB plus one byte; rename request reads are capped at 8 MiB for single-file and 32 MiB for projects. Project sources are bounded at 4 MiB, 64 reachable modules and import-discovery depth 32. The interpreter has no OS sandbox. Package 0.9 adds a separate bounded host read/create grant experiment, specified in [IO.md](IO.md); this is not a permanent language capability/effect model.

## Diagnostics and CLI

Strict compilation returns the first error with a code, message, span and optional help. Separate `recover` tooling exposes bounded lexical/parser diagnostics and an approximate AST; it does not establish type validity. The CLI adds path, severity, line and column. Code families: `E000x` lexical/input bounds; `E010x` parsing; `E020x`/`E021x`/`E022x`/`E023x` resolution/type/flow checking; `E030x`/`E031x` execution; `E0399` checked-runtime invariant failure; `E040x` rename protocol/validation; `E050x` module/project loading; `E060x` formatting/CI-check limits; `E0699` formatter validation failure; `E090x` IO/serialization. New specific codes include E0105 nesting, E0106 invalid else, E0210 immutable assignment, E0211 invalid break, E0212 invalid continue, and E0306 remainder by zero, E0108 type depth, E0109 invalid assignment target, E0213 invalid indexable type, E0214 uninferred empty list, E0215 intrinsic collection type, E0217 inferred type depth, E0220–E0226 record/payload type/field/construction failures, E0230–E0235 enum/variant/match failures, E0310–E0316 collection/text/parse/assert execution failures and E0317 value-depth failure. See [RECORDS.md](RECORDS.md) for exact record/type/construction/equality/update rules, rendering and limits. These experimental codes may change with a wire version bump. See [SEMANTIC_MODEL.md](SEMANTIC_MODEL.md) for envelopes.

`run FILE`, `check FILE`, `ast FILE`, `inspect FILE`, `effects FILE`, `recover FILE`, `fmt FILE [--check]`, `rename FILE REQUEST.json`, `project-run ENTRY [--allow-read ROOT] [--allow-create ROOT]`, `project-check ENTRY`, `project-inspect ENTRY`, `project-effects ENTRY`, `project-rename ENTRY REQUEST.json`, `--help` and `--version` are implemented. An optional final `--json` selects machine diagnostics. Successful commands exit 0, program/IO/validation failures exit 1, and usage errors exit 2. `ast`, `inspect`, and rename previews always use JSON. Verified source formatting and syntax recovery are specified in [TOOLING.md](TOOLING.md). No language test runner, release compiler, package manager or debugger is implemented. Cargo builds the host interpreter; it does not compile ORIGIN programs to native code.

## Specification growth outline

The reversible file-module rules are in [MODULES.md](MODULES.md); package identity, visibility and initialization remain open. Before expansion, specify algebraic data and exhaustiveness, generic inference and specialization, mutation/aliasing, closures, error propagation, effect/capability boundaries, resource lifetimes/destruction, structured concurrency/cancellation, ABI/FFI, contracts, compile-time evaluation, UI semantics, target equivalence, and compatibility/versioning. Each has an owner decision or experiment in [OPEN_QUESTIONS.md](OPEN_QUESTIONS.md).

## Algebraic variants and explicit user failures

[ENUMS_AND_ERRORS.md](ENUMS_AND_ERRORS.md) specifies nominal variant payloads, exact construction, exhaustive match, immutable arm-local bindings, flow exits, finite recursive type graphs and type/variant/field rename. Match evaluates once and only executes the selected arm; all variants and payload fields must be covered exactly once, with `_` for explicit payload discard. Every arm is checked, and the union of its exits contributes to return/unreachable analysis. A program may return an ordinary error enum, and generic Result/Option declarations are supported separately in 0.11. Canonical Result/? is specified separately in 0.12. No global must-handle obligation, exception/unwinding, trap catching or resource cleanup is introduced. Primitive runtime diagnostics still terminate and discard buffered output.

## Library and host boundary in package 0.9

The 0.9 IO addition did not change grammar. Current syntax wire is 0.10 after propagation and opaque integration. `import "std:io" as io;` resolves to actual bundled read-only ORIGIN code under the project compiler. Its nominal enums and exhaustive matches follow existing rules. `read_text` and `write_text_new` perform synchronous host calls, return ordinary recoverable values and require explicit independent host grants. Write failure carries creation state and acknowledged bytes. Result handling is optional; physical effects survive later runtime traps. Exact semantics, budgets, path/error rules and non-sandbox limitations are in [IO.md](IO.md). The IO experiment itself adds no new syntax, cleanup or static effect model; generic source declarations are specified separately below.

## Query-only host-effect experiment in package 0.10

The grammar, checked types and execution rules remain unchanged. Checked single-file/project compilations expose conservative transitive summaries for buffered output, file read and file create. The new CLI commands and LSP extension do not execute source or supply grants. Empty summaries exclude traps, divergence, allocation and local state; no effect typing, purity checker or automatic propagation is implied. See [EFFECTS.md](EFFECTS.md).

## Generic data and named functions in package 0.11

[GENERICS.md](GENERICS.md) specifies declaration-scoped rigid parameters, invariant nominal applications, explicit `::<...>` and bounded contextual inference, instantiated pattern/field/signature types, source parameter navigation/rename and interpreter erasure. E0240–E0244 report arity, scope, ambiguity, generic growth/work and nested application limits. Static nested application checking is bounded at 32 and inference hint lookahead at 64 expression levels/32 applications; use intermediate bindings/explicit context for deeper source. Unary and left binary chains retain iterative checking up to existing parser limits. No implicit Any/default parameter, trait system, monomorphized native code, automatic propagation or cleanup is introduced.

## Canonical Result propagation in package 0.12

[ERROR_PROPAGATION.md](ERROR_PROPAGATION.md) specifies compiler-owned `std:result`, postfix `?`, exact E, success/error control flow and bare Result acknowledgement. Only a function returning that canonical Result can propagate it; user enum names do not imply a protocol. The operator has source-owned typed metadata and editor navigation/hover. Normal evaluation order and short circuit remain intact, while errors skip subsequent work and pending assignments. Trap diagnostics and already performed physical effects retain their existing behavior. E0250–E0254 cover context/type/error/depth/discard failures. Resource cleanup, generalized error constraints, atomic IO and consumption proofs remain separate requirements.

## Opaque authority in package 0.13

[AUTHORITY.md](AUTHORITY.md) defines `opaque Name;`, nominal representation-free types and compiler-owned `std:fs`. Opaque source construction fails E0260; entry-only root acquisition from user functions fails E0261, including unused bodies. Opaque values and containing aggregates are non-printable and non-comparable; generic forwarding, annotations, resolved navigation and checked rename retain nominal identity. Explicit execution policy is necessary to disable ambient IO. Copy delegation and host-wide revocation do not establish ownership, lexical cleanup or native filesystem containment.

Package 0.14 leaves grammar/types unchanged and implements scoped FS through shared native directory handles. Diagnostic/execution IO envelopes advance to 0.10; source-level ownership, cancellation and lexical destruction remain separate. [NATIVE_FILESYSTEM.md](NATIVE_FILESYSTEM.md) defines the implemented host behavior.

## Scoped resource experiment in package 0.15

[RESOURCES.md](RESOURCES.md) specifies nominal resource declarations, compiler-owned reader acquisition, explicit else errors, direct borrowed parameters and implicit native close on every supported exit. Ordinary aliases, returns, containers and unrestricted generic resource arguments are rejected. E0270–E0273 report acquisition position, escape, protocol and generic-borrow failures. Resource bindings are immutable and sibling error bindings are ordinary data. Reads advance a shared borrowed cursor; resource values have no copied-value semantics. General owned transfer, custom protocols/destructors and asynchronous cancellation remain later rules.

## Writer protocol in package 0.16

Grammar is unchanged. [WRITERS.md](WRITERS.md) defines using-owned WriteFile, borrowed chunk writes, compiler-owned finalizer restrictions and explicit normal-exit obligations. E0280 reports a successful writer path without attempted finalization; E0281 rejects finalization through a borrowed or indirect value. Canonical Result Err/propagation/trap exits abort without sync and retain their primary cause. Typed write failures retain whole-writer creation/prefix state; source Result handling does not establish a general consumption or durability proof.

## Function values in package 0.17

[FUNCTION_VALUES.md](FUNCTION_VALUES.md) specifies explicit named references, invariant structural Fn types, bounded generic instantiation, named callback invocation, copied containers and ordered `std:list` helpers. Function values have no captures; resource signatures, intrinsic/bootstrap/finalizer references and printing/equality are rejected. Result boundaries and using cleanup retain their existing behavior. Indirect effect coverage is explicitly conservative across all address-taken source targets. Capturing closures and more precise flow/effect constraints remain separate design work.

## Explicit closures in package 0.18

[CLOSURES.md](CLOSURES.md) specifies explicit immutable capture snapshots, annotated callable signatures, private invocation values, nested/generic factories, resource/authority restrictions and bounded execution. Return/loop/Result boundaries belong to each closure. Source-derived descriptors and capture/capture-read references preserve original binding identity through checked edits; effect queries include anonymous code in the conservative target union. Borrowed/mutable captures, native representation and precise effect constraints remain open.

Package 0.20 adds reversible compiler/editor admission and metadata work controls, host-configurable aggregate limits and independent rejection/repair evidence; [ANALYSIS_LIMITS.md](ANALYSIS_LIMITS.md) defines the bounds and their limits.

Package 0.21 adds a provisional structured typed execution IR query, checked generic instantiation seeds and a reference-only lowering roundtrip. [TYPED_IR.md](TYPED_IR.md) defines the supported scope, source/binding/type/resource evidence and the separate direct-evaluator/backend work.

Package 0.22 adds direct structured IR dispatch/indexed frames with explicit capacity admission, preserved source/control/resource behavior and differential/physical IO observations. [DIRECT_IR.md](DIRECT_IR.md) defines the provisional engine, shared-kernel evidence limits and subsequent target work.
