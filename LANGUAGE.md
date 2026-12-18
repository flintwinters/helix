# Helix Language Reference

Syntax, evaluation, types and machine semantics. Read in order; each part
builds on the previous one.

1. **Core language:** quick start, values, expressions, functions, builtins.
2. **Types and configuration:** first-class types, imports, checking, shapes and drift.
3. **Errors and limits:** error kinds, debugging and recovery, resource bounds.
4. **Machines:** immutable machines, source evidence, promises, disk snapshots.

Elsewhere: [LIBRARY.md](LIBRARY.md) owns `std:` modules, testing, data toolkits
(YAML, JSON, CSV), source search and the streaming `exec`/`search` CLI.
[HOST.md](HOST.md) owns effects, caller grants, commands, SSH and recovery journals.

Any lowered execution representation must preserve the YAML model: its readback
`read: L -> YAML` is injective on reachable states, satisfies
`read(lower(y)) = y` without losing source structure, names, order or spans, and
commutes with execution (`read(step_L(s)) = step_YAML(read(s))`). YAML export must
be available wherever the machine is observable. Differential tests through
readback must establish these properties for the implemented lowering.

Transition boundaries: a transition may complete a pure builtin region or a
call of the lowerable pure subset in one step. States inside such a region are
not transition boundaries and cannot be checkpointed; every boundary that both
tiers reach exports identical YAML, and results, errors and budgets are equal.
`HELIX_NO_FAST` selects the stepwise transition function, where every node visit
is a boundary. A checkpoint taken by either function resumes under the other.

## Quick start

```yaml
# program.yaml
test: !import ['std:test']
twice: !fn
  - [x]
  - !let
    - {result: !mul [!ref x, 2]}
    - !if [!lt [!ref result, 0], 0, !ref result]
answer: !map [!ref twice, [-1, 2, 3]]
verify: !test.equal [!ref answer, [0, 4, 6]]
```

- `!ref name` reads a binding or parameter. Bare scalar names in argument
  positions are data. `!name [arg, ...]` calls the actor `name`, such as
  `!add [1, 2]` or `!math.square [6]`; `fn`, `let` and `if` are actors too.
  `!call [!ref f, arg, ...]` calls a computed function.
- Use bracketed collections for short expressions and indented block
  collections for nested expressions. Inside brackets or braces, use flow
  syntax for every nested collection.
- `append([1], [2, 3])` produces `[1, [2, 3]]`. Use `concat([1], [2, 3])`
  for `[1, 2, 3]`. Call a named function with `!twice [2]` and
  pass it as a value with `!ref twice`.
- Run `helix check program.yaml` for static diagnostics and
  `helix run program.yaml` to evaluate it. A failed `std:test.equal`
  includes both values in `error.data`. Use `helix run --details program.yaml`
  when you need the inspection object table.
- Use `helix find WORDS --limit 3 --examples` to look for operations,
  `helix builtins NAME` for a builtin, and `helix std MODULE.EXPORT` for a
  library function and its import syntax.

A Helix program is a YAML document. `helix run program.yaml` emits a state document:

```yaml
status: finished        # ready | running | finished | error | signaled
root: { ... }           # every value, evaluated
```

On failure `status: error` and an `error:` block replaces `root:` with `kind`, `message`, `line` and `column` (both 1-indexed). Errors within source also carry an exact `reference`: a list of string keys and integer list indices. The root is `[]`; an empty key is `[""]`, and a slash in a key stays inside that string.

## Values

| Kind    | Source examples            | Notes |
|---------|----------------------------|-------|
| integer | `42`, `-7`                 | 64-bit, overflow is an error |
| float   | `3.5`, `1e3`, `2.0`        | finite only; `inf`/`nan` never appear |
| string  | `hello`, `"hello, world"`  | strings are literal regardless of scalar style |
| boolean | `true`, `false`            | |
| null    | `null`, `~`                | |
| list    | `[1, 2, 3]`, block `- x`   | elements are evaluated |
| map     | `{a: 1}`, block `k: v`     | string keys; values are evaluated in canonical key order |
| function | `!fn [[x], !add [!ref x, 1]]` | direct code and lexical environment; distinct from list data |
| vm | `!vm [!fn [[], 42]]` | immutable execution state; created ready without running its body |

## Expressions

Calls, references and literal boundaries use explicit YAML local tags. A call is
tagged with its actor's name: `!add [!ref x, 1]` is the same expression as
`!call [add, !ref x, 1]`. `!call` remains for computed actors and for names that
cannot be tags (`call`, `ref`, `literal`, YAML keywords). Untagged sequences are
always data. Equivalent singleton maps remain supported, including in JSON source:

```yaml
x: 2
answer: !add [!ref x, 1]
names: [add, x, 1]
reserved_data: !literal {"!call": [add, 1, 2]}
```

Write source with these tags. They normalize into the singleton maps
`{"!call": ...}`, `{"!ref": ...}` and `{"!literal": ...}`, including inside literal
payloads; that representation appears in JSON source, error paths and
inspection output, and is not a second YAML spelling to write by hand. JSON cannot
carry tags, so JSON source writes these maps; the older spellings `$call`, `$ref` and
`$literal` remain accepted aliases there and in saved states. A singleton alias map outside
a literal payload normalizes to the `!` key; inside a literal payload it is data and keeps
its spelling. `!ref` treats its scalar
text as a string regardless of quoting; tagged mapping keys are rejected.
An actor tag requires a sequence (`!now []` takes no arguments); an unknown actor
name is an `unbound` error. Functions use `!fn [...]`; there is no separate function syntax.

`!call` contains a nonempty sequence: an actor name or computed function expression followed by arguments; an actor tag supplies the leading name itself. `!ref` contains a nonempty lexical name; it resolves through enclosing maps and function environments, with dotted names selecting members. `!literal` returns its complete payload as data, including any nested reserved maps. Only singleton maps with these keys select syntax. Malformed reserved forms fail explicitly. Other maps evaluate their values; sequences evaluate their elements as data sequences, never implicit calls. Scalars are literal regardless of quoting style. All runtime maps, including constructed maps and codec results, use lexicographic Unicode string-key order. Canonical mapping traversal makes source field order irrelevant; use a sequence or explicit control flow when ordering matters.

`./manage.py runtime fmt FILE` emits width-aware source YAML without execution,
using local tags and block layouts for functions, bindings, branches and iteration bodies. Short
expressions and data collections stay inline when they fit within 100 columns;
larger collections use one entry per line.
It also accepts normalized JSON or YAML maps such as `{"!call":["add",1,2]}` (or the `$call` alias) and
emits tagged source; use `!literal` to protect reserved singleton maps intended as data.
Formatting verifies the parsed program is unchanged. Comments are re-attached by structural
path (a standalone comment precedes the next entry, a trailing comment stays with its entry,
leading header comments stay first) and the result is verified again; scalar presentation and
key order are normalized.

The supported YAML subset has string mapping keys, finite scalars, sequences and mappings. Duplicate keys, cyclic aliases, unknown custom tags and non-string keys are rejected. Acyclic aliases expand under resource bounds at the occurrence’s lexical scope; standard scalar tags (`!!str`, `!!int`, `!!float`, `!!bool`, `!!null`) and collection tags (`!!seq`, `!!map`) are supported. Integers include hexadecimal and octal notation within signed 64-bit bounds; floats remain finite. This is a semantic model over YAML representation nodes, not support for every YAML construct. JSON source has identical language meaning to equivalent YAML. Reformatting scalar styles or permuting mapping entries cannot change a program's meaning.

Ordinary result data is emitted without executable wrappers. To reexecute arbitrary result data, wrap the whole value in `!literal` so reserved singleton maps stay data. Function and machine inspection graphs are not executable serialization.

References resolve to the nearest enclosing map defining the name; inner definitions shadow outer ones. Function parameters and `let` bindings are in scope inside their bodies. A field's own value outside a `fn` body resolves its name in the enclosing scopes (so `port: !ref port` reads an outer `port`), while dotted roots such as `!ref port.x` still see the entry itself (so `{order: !ref order.id}` reads the field it defines, even inside `fn [order]`; rename one). Pure reference loops and real self-dependencies are `cycle` errors.

Values are immutable: `set` and `append` return new values.

## Functions and local names

`!fn [[params], !ref body]` declares a function; give it a name by putting it in a map: `{double: !fn [[n], !mul [!ref n, 2]]}`. A `!call` whose actor resolves to such a function invokes it: `!double [4]`. Arguments are evaluated first (left to right) and bound to the parameters; a wrong argument count is an `arity` error blamed on the call. A function evaluates to a dedicated function value; inspecting or printing it does not turn its code into a data list.

The outer brackets of any `!name [a, b]` hold the call's arguments, and the
same call may be written with one `- ` item per argument. `fn` takes two
arguments, the parameter list and the body, so `one_line` and `block` below are
the same function. Its parameter list is `[n]` in both; the one-line `[[n], ...`
is the argument list's bracket followed by the parameter list's.

```yaml
one_line: !fn [[n], !mul [!ref n, 2]]   # !fn [parameters, body]

block: !fn                             # one item per argument
  - [n]                                # parameters
  - !mul [!ref n, 2]                   # body
```

Scope is **lexical**, through parent links: a body sees its parameters, then the maps enclosing the *definition* (not the caller), so a function closes over the object graph it is written in. Recursion works through the function's own name. Calls nested deeper than 200 fail with a `depth` error blamed on the call. Functions are values: pass or return them, bind them with `let`, and store them in lists and maps. `!call [call, !ref function_expression, !ref arg, ...]` calls any computed function; a named binding holding a computed function can also head a call. Iteration and `try` accept computed functions too. `!type [!ref f]` reports `function`, and `function` is a primitive type usable in annotations. A data list beginning with `fn` is still a list, regardless of quoting.

Functions retain their original immutable code and lexical environment, including lazy source bindings. Passing a function never emits or reparses source, and creating one does not execute its free bindings. Different constructor calls retain independent environments. Functions compare structurally by original code and captured lexical bindings (code retains scalar kinds and sequence order; scalar style and mapping presentation order do not participate); recursive bindings are compared with cycle detection. This is not a proof that two functions compute the same result. Function errors retain their original source spans and module identity.

`!try [!ref expr, !ref handler]` evaluates `expr`; if that fails, `handler` (a function name or inline `fn`) is called with the error as a map (`kind`, `message`, `reference`, `line`, `column`, as in saved error state) and its result replaces the failure. Without a failure the handler never runs. `!assert [!ref cond]` / `!assert [!ref cond, message]` returns `null` when `cond` is `true`, otherwise fails with an `assertion` error carrying the message. `!raise [!ref kind, !ref message]` / `!raise [!ref kind, !ref message, !ref data]` fails with a user-chosen `kind` string (a non-empty string), message and optional plain-value `data` payload, blamed on the `raise` expression; it has the same shape as a builtin error and `data` appears in the error map. `!raise [!ref error]` re-raises a caught error map (so a handler can match the kinds it expects with `cond` and re-raise the rest rather than swallow them).

`!let [{name: value}, !ref body]` evaluates `body` with the bindings in scope. Bindings see each other (mutually, as in a map) and are evaluated only when used; a self-dependent binding is a `cycle`.

**Iteration** takes a function (a name or inline `fn`) first, like every actor: `!map [!ref f, !ref list]`, `!filter [!ref f, !ref list]` (`f` must return a boolean), `!fold [!ref f, !ref init, !ref list]` (`f` takes accumulator then element); `map` also serves ordered effects. `!until [!ref done, !ref step, !ref init]` repeats `state = step(state)` until `done(state)` is `true` and returns the state; more than 100000 steps is a `limit` error.

**Evaluation order**: map fields by canonical string-key order, sequence elements and arguments left to right, all of them, except the forms that choose: `if`, `cond`, `and`, `or` (lazy), `fn` (body not run until called), `let` (bindings on use). Outside functions, memoization is per node. During an active function call,
a computed `let` binding can share its ordinary-data result across reads,
including by callbacks that capture that activation. Reads demand the binding
lazily. Sharing ends when the owning call returns. An evaluation that requests
an effect, advances a child machine, enters type time, or encounters an error
does not populate the cache. Functions and machines are not cached here.

`!finally [!ref expr, !ref cleanup]` evaluates `expr`, then evaluates `cleanup` whether `expr` succeeds or fails. A successful cleanup discards its own value and preserves the original result or error. A failing cleanup replaces the original result or error. Cleanup is an expression, not a callback; use a function call when needed. This applies to evaluation errors; parse and import failures happen before evaluation.

## Type rules

Mixed integer/float equality and ordering compare exactly, including integers beyond the exact integer range of floating-point numbers. Arithmetic promotion still rounds to floating-point precision.

No implicit conversion, with one exception: **numeric promotion**. `int` op `int` is an `int`; if either operand is a `float` the result is a `float`. Everything else needs an explicit `str`, `int` or `float`.

## Builtins

**Arithmetic** (numbers): `add`, `mul` (2 or more args, left fold), `sub`, `div`, `mod` (exactly 2), `neg` (1). Integer `div` and `mod` truncate toward zero. Dividing by zero is `divide_by_zero`; integer or float overflow is `overflow`.

**Comparison**: `eq`, `ne` work on any values structurally (numbers compare by value, so `1` equals `1.0`). `lt`, `le`, `gt`, `ge` compare two numbers or two strings.

**Logic** (booleans only): `not`; `and`, `or` take 2 or more args, are *lazy* (stop at the first `false` / `true`, never evaluating the rest) and return a boolean. `!if [!ref cond, !ref then, !ref else]` evaluates only the chosen branch. `!cond [!ref c1, !ref v1, !ref c2, !ref v2, ..., !ref default]` tests the conditions in order and evaluates only the value of the first `true` one, else the default (a missing default is an `arity` error).

**Collections** (strings index by character):

| Form | Result |
|------|--------|
| `!len [!ref x]` | length of a string, list or map |
| `!concat [!ref a, !ref b, ...]` | all strings, or all lists |
| `!slice [!ref x, !ref start, !ref end]` | half-open range of a string or list; requires `0 <= start <= end <= len(x)` |
| `!get [!ref x, !ref key]` / `!get [!ref x, !ref key, !ref default]` | list index or map key; `missing` error without a default |
| `!set [!ref x, !ref key, !ref value]` | replaces an existing list index, or inserts/replaces a map key |
| `!append [!ref list, !ref v, ...]` | list with values added at the end |
| `!keys [!ref map]` | list of keys |
| `!has [!ref x, !ref y]` | map: key present; list: element present (by `eq`); string: substring present |

**Conversion and inspection**: `!str [!ref scalar]`, `!int [!ref x]` (floats truncate toward zero; strings must parse), `!float [!ref x]`, `!type [!ref x]` (`integer`, `float`, `string`, `boolean`, `null`, `list`, `map`, `function`, `vm`). A type is a value: a primitive name or a declaration map. `!is [!ref x, !ref t]` tests `x` against any declared type (or `any`); an unknown name is a `type` error.

## First-class types

`any` is the top type: every value inhabits it. `never` is the bottom type: no value inhabits it, including `null`, and it is a subtype of every type. `null` itself remains inhabited by the null value. A `list_of never` accepts only the empty list; a `map_of never` accepts only the empty map. Adding `never` to a union does not change its accepted values. Subtyping remains conservative: it does not discover every empty type or normalize declarations.

Types use ordinary value evaluation: `let`, function arguments and results, collections, conditionals and iteration all work with primitive names, records, unions, enums, literals and refinements. Constructors validate computed type arguments and blame the offending argument when it is not a type.

The checked constructors `list_of`, `map_of`, `optional`, `default`, `union`,
`enum`, `literal`, `record`, `with_field` and `secret` assemble their results
through `std:type_descriptor` in the ordinary evaluator. The runtime retains
the shared type/field checker and argument diagnostics; annotations and defaults
do not use a second checker. The module's `build(actor, args)` is the assembly
implementation, not a replacement for the checked public constructors. Its
immutable record updates copy growing maps, so large records can incur quadratic
copying costs and all policy execution shares the caller's resource budgets.
`with_field` validates the replacement spec and every retained field through the
same field parser as `record`. A malformed retained field raises `type` at the
input record argument; replacing that malformed field itself is allowed because
its old spec is discarded. Migration: repair or remove malformed sibling specs
before extending a hand-built record. Record construction and value checking also
validate declared defaults through the ordinary predicate engine, even when a
supplied field hides a default or an empty collection hides its element type.
Invalid defaults are declaration errors with structured expected/actual values and
`declaration_path`, not ordinary membership rejection. Checking never inserts a
default into the supplied value. Structural parsing and `subtype` remain proof-only:
they validate descriptor shape but do not execute default predicates or certify defaults.
Repeated extensions also reparse growing field sets; they do not certify or cache
the validity of arbitrary descriptor data.

```yaml
list_type: !fn [[t], !list_of [!ref t]]
strings: !list_type [!ref string]
at_least: !fn [[minimum], !refine [!ref integer, !fn [[n], !ge [!ref n, !ref minimum]]]]
positive: !at_least [1]
valid: !is [5, !ref positive]
```

The pure type constructors are `list_of`, `map_of`, `record` (alternating field names and specs), `optional`, `default`, `union`, `intersection`, `tuple_of`, `enum`, `literal`, `refine`, `function_of` and `pure_function_of`. Records are closed. `fields` returns a record or shape's field specs as a map, including optional/default wrappers; `with_field` adds or replaces a record field. The `std:types` module derives records using ordinary functions: `from_fields(specs)` reconstructs a record from reflection, `without_field(t, name)` drops a field (an absent name is unchanged), and `optional_fields(t)` makes required fields optional while retaining existing optional fields and defaults. These functions use canonical field order and return fresh records; projecting a shape's fields does not copy its parents, fixed values or provenance; `redeclare(shape, parents)` recovers a shape instead: it re-runs `extend` with the fields and values that provenance attributes to the shape itself and preserves the complete original constraint list, using the existing subtype proof to reject loss of merged requirements (then `realize` if it was realized), so constructor-produced descriptors are recovered `eq` to the original when given the original parent shapes and raises the usual `type` or `conflict` error otherwise. They fold over the existing checked constructors, with no separate type evaluator. `!subtype [!ref a, !ref b]` checks the existing structural type algebra conservatively: arbitrary predicates are not proved equivalent. `!violations [!ref value, !ref t]` returns every nested violation; `!expect [!ref value, !ref t]` returns the value or raises a structured type error containing those violations.

Subtyping uses conservative internal type identity and `any` as the top type. Predicate identity requires the same retained source and exact captured values, including numeric representations; independently written but equivalent predicates may remain unproved. Bind and reuse a predicate when it is intended to represent the same obligation. Lists and maps are covariant in their element type. A union is below a type when every alternative is below it; a type is below a union when one alternative covers it. Enums and literals accept values by structural equality, including exact mixed integer/float equality. Subtyping must cover every representation equal to each listed value, rather than checking only the representation written in the declaration. Scalar alternatives and structural collection checks are bounded; proofs involving arbitrary predicates over representation-varying collections may be declined. A refinement is below its base; proving a value belongs to a refinement still runs its predicate. Closed records admit no fields outside the target record, each source field must have a subtype of the corresponding target field, and every required target field must be required in the source. Defaults do not change membership. Unproved relationships return `false`; no theorem prover runs for arbitrary predicates.

`union` is the least upper bound and `intersection` the greatest lower bound of their members (`{type: intersection, of: [...]}`, at least one member). A value belongs to an intersection when it fits every member, and its violations are the union of each failing member's violations at their own paths. Subtyping is exact for `T <: intersection(Bs)` (below every member) and sound but incomplete for `intersection(As) <: T` (some member is below `T`, or two members are definitely disjoint, which makes the intersection empty and below everything); a bound needing several members jointly is unproved. Refinements intersect by running every predicate. Closed records stay closed, so the intersection of two records with different field sets has no inhabitants; merge fields with `with_field`, `extend` or `from_parents` instead. Optional fields keep their per-member meaning: each member independently admits or demands the field. No normalization rewrites an intersection and its declaration is retained as written.

`tuple_of(T0, ..., Tn)` (`{type: tuple, of: [...]}`, possibly empty) admits exactly the lists with one item per position, each fitting its type; a wrong length is one `length` violation at the list, and a wrong item is blamed at `/index`. Tuples are covariant per position, only same-length tuples are related, and a tuple is below `list_of U` when every position is below `U`. A list type is never below a tuple. Records are closed, so there is no width subtyping: a record is below another only with the same field set, depth-wise; open rows are not provided. `map_of(V, K)` optionally types the keys: every key must fit `K` (a violation with rule `key` at the entry's path), and omitting `K` means `any`, so existing descriptors are unchanged (`{type: map, of: V, keys: K}`). Maps are covariant in both. 

`rec(name, body)` declares a recursive type (`{type: rec, name, of}`) and `var(name)` (`{type: var, name}`) refers to the nearest enclosing `rec` of that name: `rec(t, union(integer, list_of(var(t))))` is nested lists of integers. The binder is explicit data, so a type's meaning never depends on the surrounding scope and it round-trips like any descriptor; a binding that refers to itself through ordinary evaluation is still an evaluation cycle error. Constructors accept a `var` before its `rec` exists so bodies can be built from parts; `rec`, membership, subtyping and annotations require a complete type. **Guardedness:** a `var` must sit under a list, map, tuple, record, shape or function type, never only under unions, intersections, refinements or other `rec`s, so `rec(t, union(integer, var(t)))` is a `type` error naming the variable; an unbound `var` is a `type` error. **Unfolding:** a `rec` is equivalent to its body with each `var` replaced by the whole `rec`. Membership unfolds on demand and terminates because every unfolding consumes part of the finite value. Subtyping is coinductive: a pair of types met again while being proved is assumed, the assumption stack is bounded (256) and exhaustion is unproved (`false`). `eq` is declaration equality, so alpha-renamed recursive types are not `eq` but are `equivalent` when the proof goes through. Overlap with recursive types is conservative (assumed possible), and a recursive type with no finite inhabitants, such as `rec(n, record(next, var(n)))`, is not discovered to be empty by `subtype`.

Equivalence is mutual subtyping, `subtype` in both directions; like `subtype`, `false` means "not proved", not "different" (`union(a, b)` and `union(b, a)` are equivalent but not `eq`; `integer` and `float` are neither). `eq` stays declaration equality. A shape's constraints from several parents are intersected: the child keeps the deduplicated union of its parents' predicates, so it is below every parent and no parent is below it, and parent order does not change the result (`shape_constraint_intersection`).

For example, `literal(1)` accepts both `1` and `1.0`, so it is below `integer | float` but not below `integer` alone. The same rule applies inside lists and maps. Code that previously used an integral numeric literal to narrow an integer field should use `refine(integer, predicate)` with an equality predicate when the integer representation is required, or permit both numeric types. This corrects subtype proofs; literal membership and numeric equality are unchanged.

`!function_of [[param_types...], result_type]` describes a function: `{type: function, params: [...], result: T}`, and the bare `function` is the type of every function. Parameter and result types may be function types, so higher-order signatures nest. A function inhabits a function type when its declared annotations prove it: the same number of parameters, each target parameter type a subtype of the declared one (contravariant), and the declared result a subtype of the target result (covariant). An unannotated parameter is `any` and accepts every argument; an unannotated result is `any` and promises nothing, so it only satisfies a result of `any`. Membership evaluates the annotations in the function's own lexical environment without calling it, through the same predicate-aware engine requests; a failing annotation is a violation, not a crash. Subtyping between function types follows the same variance, and every function type is below `function`. Violations name both signatures, for example `expected function (integer) -> integer, got function (any) -> any`. Annotated parameters and results therefore check callbacks when a function is called (`types_function_signatures`). `!pure_function_of [[param_types...], result_type]` is the same type with an effect contract, `{..., pure: true}`: the function must also be provably free of effect requests, judged from its source without calling it. The analysis scans everything the function can reach by name (its body and annotations, the functions and bindings it mentions, imported modules it names; called or not, so the answer is conservative). It is not provable when the scan finds `effect` or `step`, or a call whose callee it cannot see: a parameter not annotated with a `pure_function_of` type, or a computed callee. Recursion and iteration over visible pure functions are provable. Predicates a value carries into `is`/`expect` run when the check does and are not tracked. A pure function type is below the same type without the contract, never the reverse, and violations say `(not provably pure)` when purity alone was missing (`types_function_purity`). Annotate callback parameters with a `pure_function_of` type to write higher-order functions that stay provably pure, such as those required in `type_time`.

Violation lists use depth-first traversal. Lists visit increasing indices; maps
visit canonical string-key order. Records visit declared fields in canonical key
order (including missing required fields), then unexpected fields in canonical
key order. Nested violations stay together at their field or index. A rejected
union emits one violation at the checked value, with alternatives named in
declaration order, rather than concatenating each alternative's violations.
Each entry contains `at` (inside the checked value), a readable `expected` type
label, the original `actual` value, `actual_present`, a stable `rule`, and
`message`. Missing fields have `actual_present: false`; a present null has
`actual_present: true`. Predicate entries also carry `predicate` source, path,
reference segments and line/column, identifying the named or inline rule.
Predicate rejection is a normal violation. A raised error or non-boolean result
raises `predicate` from `is`, `violations`, `expect`, annotations or default
validation, blamed on the predicate with collected violations and, for a raised
error, its original `cause`. Unions retain failures from predicates they reached;
they skip later alternatives after an accepting alternative.
Refinements check the base first and only run their predicate if the base passes;
this also applies when the base is another refinement. Refinements can wrap the
existing type constructors and serve as collection elements or required,
optional and defaulted fields. Shape membership also enforces fixed values and
constraints, as described below. `types_violation_order` and `types_refinement_composition` fix
these ordering and composition contracts.

`eq` on types is structural equality of their declaration values: record field order is ignored, list order (including union members and enum alternatives) is significant, and defaults and captured predicates participate. This is declaration equality, not equality of the sets of accepted values. In particular, language-equal closures can distinguish integer and float captures in their bodies. Subtyping, merged field agreement and constraint deduplication therefore use stricter predicate identity; `eq` itself is unchanged. Reconstruction preserves distinct original predicates rather than subtracting them with language equality. Types retain their readable declaration maps in saved state and round-trip through the same evaluator.

### Type core

The type core is the reference semantics the implementation is checked against.
It covers `any`, `never`, `null`, `boolean`, `integer`, `float`, `string`, `list`, `map`,
`literal`, `enum`, `union`, `intersection`, `list_of`, `map_of` (with optional `keys`),
`tuple_of`, closed `record` with optional and defaulted fields, and `rec`/`var`. It
excludes refinements, shape fixed values and constraints, function and pure-function
types, `secret`, `vm` and promises: these keep the rules above without core evidence.

- **Values.** null, booleans, signed 64-bit integers, finite floats, strings, finite lists of values
  and finite maps from strings to values. Equality `≈` is structural; an integer and a
  float are equal when numerically exactly equal (`0 ≈ 0.0 ≈ -0.0`, but `2^53+1 ≉ 2^53` as a
  float); booleans are never numbers.
- **Membership `v : T`.** Every `v : any`; no `v : never`; a primitive admits its kind.
  `v : literal(x)` iff `v ≈ x`; `enum(xs)` iff `v ≈` some member. A union needs some member and an
  intersection every member. `list_of(T)` needs every item `: T`; `map_of(T, K)` needs every key
  `: K` and value `: T`; `tuple_of(T1..Tn)` needs length `n` and each position. `record(F)` admits
  no key outside `F`, requires every required field, and checks each present field (defaults do not
  affect membership). `v : rec(n, B)` iff `v : B[n := rec(n, B)]`; guardedness makes this a
  recursion on `v`, so membership terminates.
- **Evaluation and effects.** Type constructors are pure functions from declarations to descriptors
  that raise `type` for malformed input. Core judgments evaluate no caller code, and an effect
  requested inside `type_time` fails with `purity` and `phase: type`.
- **Subtyping.** `A <: B` means every `v : A` has `v : B`. `subtype` is sound for it by the rules
  above. It is complete when `A` is an *explicit finite type*: `never`, `literal`, `enum` or a union
  of these, with `B` in the core. Elsewhere `false` means "not proved". Known gaps are splits
  across union members (`boolean` against `literal(true) | literal(false)`, a tuple against a union
  of tuples), jointly bounding intersections and empty recursive types.

| Operation | Decision | Bound | Unfinished work |
| --- | --- | --- | --- |
| `is`, `violations`, `expect` | exact on the core; predicates run caller code | evaluator budgets; `rec` unfolds against the finite value | `limit`/`depth` error, never an answer |
| `subtype` | sound; complete only on the fragment above; runs no predicate | 256 recursive-type assumptions; per-scalar representation alternatives | `false` (not proved), same as unproved |
| `std:proof.derive` | `proved`, `disproved`, `exhausted` or `unknown` | finite domains of at most 1024 values; evaluator budgets | `exhausted` or `unknown` result; malformed declarations raise `type` |
| `std:test.finite_values` | exact on its fragment | evaluator budgets | `unsupported` error outside the fragment |
| `check` | bounded static fragment | 8 constructor levels, 4096 descriptor values | `unchecked` and `exhausted` entries |

Evidence: the `type_core` suite restates this core as an independent oracle. It generates
fixed-seed types and values, and checks that `is` agrees with core membership, that every
proved `subtype` holds for core witnesses, and that `subtype` is complete on the finite fragment.
Minimized counterexamples are kept in `tests/fixtures/type_core/regressions.yaml` and replayed
first. `type_algebra` checks algebraic laws. This is tested correspondence, not a proof, and formal soundness is not
claimed or pursued.

### Type-time evaluation

`!type_time [!ref expression]` marks an explicit pure region in ordinary evaluation. It can compute a type or any intermediate value with the same lexical bindings, functions, iteration and errors as other code. Both `run` and `check --evaluate` use this form identically. The command selects scheduling and error collection; only `type_time` enters the purity boundary. Preflight discovers selected closed body regions as described below; it does not validate every uncalled function body.

| Mechanism | Evaluation | File inputs | State metadata |
| --- | --- | --- | --- |
| `run` | Stops at the first uncaught failure | Permitted by the loader policy | A single `error`; type-time failures also put `phase: type` on the state |
| `check --evaluate` | Collects independent failures | Same loader policy as `run` | `mode: check`; each entry in `errors` retains its own phase |
| `!type_time [!ref expr]` | Evaluates an explicit pure region under either command | Uses immutable linked modules admitted by the loader policy | Errors raised in the region carry `phase: type` |

The region shares the caller's recursion, iteration, node-visit and produced-value budgets; nesting never resets them. It recomputes dependencies in a phase-local cache, so an earlier caught run-time error cannot masquerade as a type-time diagnostic. Errors raised inside carry `phase: type` alongside their usual kind, message, location, payload and call sites. `try` can catch them inside or outside the region. Under `run`, an uncaught failure also puts `phase: type` on the saved VM state and stops evaluation. Under `check --evaluate`, it retains that phase in the `errors` list while independent entries are evaluated; the state has no aggregate phase. Leaving the region, including after a caught error, restores the caller's phase.

Preflight: before the first run-time step, `run` evaluates every region outside a `try` operand, the function given to `vm`, a function body and an import: mapping entries, sequence items, computed call heads, call and iteration arguments, `let` bindings and bodies, and every operand of `if`, `cond`, `and`, `or` and `finally`, including unchosen branches and unreferenced bindings. A failing region stops the run before any effect is requested, even when an effect sorts earlier. A function body is entered when the function is reached (a name resolving to a `fn` in a scanned position, or a `fn` literal used as a call head or operand) and only regions the source dependency scan proves parameter-independent are hoisted. This proof is conservative: it follows named bindings without substituting call arguments, so even a helper called with constants can keep a region deferred when the helper body reads parameters. Deferred regions still record their actual pre-existing inputs; a region that reads none leaves no input entry. Open regions run when the call happens, `try` still catches failures of regions it encloses, and a function nothing reaches stays unchecked. Results of root-level regions are memoized and reused by the run; body regions are recomputed by each call.

The scan follows source structure without executing a callee selector: both branches of a computed head are scanned like other branches. Parameter dependencies anywhere in that head keep its region open, including dependencies through lexical bindings or captures. Regions in function bodies not reached by this source scan keep ordinary call order; a returned function can still be discovered when its literal appears in a scanned operand. `check --evaluate` instead traverses independent root entries with the same evaluator; it does not run the whole-program preflight schedule or inspect unreachable branches merely to collect their phase errors. A reached region has the same purity, inputs and error contract under either command.

The retained scheduling boundaries serve distinct existing workloads:

| Boundary | Preserved behavior and reason |
| --- | --- |
| `try` operands | Regions run under the installed handler. Provider planning and batch validation need per-input failures as values; hoisting them would bypass recovery. |
| Function given to `vm` | The child owns its execution and failure state. A parent can retain and step a failed child without failing itself. |
| Parameter-dependent function region | The region runs with the current call frame and records its inputs. Provider planning depends on supplied observations; a higher-order callback or selector is an input too. |
| Unreached function and import root | Importing reusable policy does not execute every declaration. A statically reached imported function still participates in closed-region discovery. |
| Unchosen branches outside these boundaries | Closed validation runs before earlier effects, even when a branch would be skipped. The existing preflight golden cases fix this deliberate early-validation rule. |

These boundaries retain one evaluator, one purity guard and phase-local memoization; preflight only schedules ordinary evaluation. The `type_time`, `execution` and provider suites cover the resulting interactions. Migration for computed heads: closed failures previously missed by the scan now precede runtime effects; parameter-dependent heads previously hoisted without their frame now run with their arguments. Use `try` when failure must be handled in runtime order, as with other placements. Successful `check --evaluate` runs no longer incidentally execute the run preflight schedule after collection; an unrelated sibling error therefore cannot change branch reachability. Check results retain type-time inputs across independent entries, including captures in memoized closures, under the same shared budgets.

Determinism: a region's result is determined by the complete linked source graph and the run-time values it reads. Effect requests are rejected inside the phase and its dependencies are recomputed purely, so the only run-time data that can enter is a parameter or captured value from a frame that predates the region. The machine records each such value for an outermost region (a function by its source node, since its captured values are recorded when read). The state lists `type_time_inputs: [{location, reads: [{function, name}]}]`; inspection adds the values. Input deduplication preserves ordinary-data representations, including integer versus float, signed zero, and nested values. Exact repeated reads deduplicate; equal numeric values with different representations remain separate entries. The compact summary can therefore repeat a location/name pair whose inspected values differ. A region that reads none leaves no entry, and preflighted regions are always closed. Recording is bounded by the value budget and exceeding it is a `limit` error.

File and embedded `std:` imports use the same pure evaluation boundary. The loader reads, authorizes and links module source before evaluation; evaluating an import reads the retained graph, not the filesystem. Missing files, import cycles and confinement failures remain load errors outside `try`. Reproducibility across fresh loads requires preserving every transitive module source as well as the main program; a path alone does not pin its contents. Existing machines retain their loaded graph when files change. Explicit effect requests for clock, randomness, environment, network and other host operations are rejected before yielding in type time, including requests in imported functions. Import roots are not scanned merely because they are imported. As with local functions, closed regions in a statically reached imported function can be preflighted; other module regions run when reached. Migration: pure regions formerly rejected solely because a file import existed now evaluate normally; callers must not rely on that former `effect` error as an import authorization check. Use loader confinement for that policy.

A shape descriptor is ordinary data: `!get [!ref shape, parents]` gives immediate parent names in declaration order. `!open_fields [!ref shape]` returns a map of required field names to their declared specs that still need values. Fixed, defaulted and optional fields are omitted; a realized shape has no open fields. This uses the same field interpretation as realization. It and `fields` return ordinary data suitable for further type construction.

## Libraries and imports

`!import [helpers.yaml]` loads a Helix document. Relative paths resolve from the importing file's directory; stdin resolves from the working directory. All imports are linked at load time, including imports inside functions and unchosen branches. The specifier is a literal string, quoted or plain, never an evaluated expression. Missing files, unknown standard modules and circular dependencies fail before execution, outside `try` handlers.

A library normally exports a map. Every key is public; its definitions resolve lexically inside the library and cannot see the importing program's names. A directory import loads its `main.yaml`; imports inside it resolve relative to that directory. Single-file libraries remain ordinary YAML files; directory entrypoints are optional for multi-file libraries and hierarchies. Standard modules are imported as `std:name`. Files are identified by canonical path and linked once per program. Imports can themselves import other libraries. There is no package registry, version resolver or implicit search path.

```yaml
math: !import ['std:math']
helpers: !import [helpers.yaml]
answer: !math.square [6]
```

Dotted references select map members (`helpers.constant`, `helpers.nested.function`); an exact lexical binding containing dots takes precedence. Use imported functions as call heads or iteration callbacks, such as `!map [!ref math.square, [1, 2, 3]]`. Missing members in argument position are `unbound` errors; an unresolved call actor is an `unbound` error. Module errors include `file`; their `reference`, `line`, and `column` refer to that file.

Exact-name precedence searches the entire lexical chain before trying a namespace
base, including for parameter names containing dots. Static call checking, purity
analysis and preflight discovery use this same precedence. A function annotation
on a parameter describes the parameter itself, not a member selected from it;
such member calls remain unproved by these analyses.

Member lookup traverses ordinary source maps lazily, without evaluating unrelated
fields. When an intermediate binding computes a map, the ordinary evaluator
evaluates that expression before selecting the remaining members. A module can
therefore use `let` to keep implementation bindings internal and return an
explicit map of exports; callers retain the same dotted-reference and call syntax.

Imports evaluate to their document's value. Finished output embeds the evaluated library value through the same named object graph used for other functions. Imported functions keep direct references to their original module code and scope. This output is inspection data; keep the original sources and dependencies to run the program again.

Standard libraries are Helix source embedded in the executable. See the
[standard library catalog](LIBRARY.md#standard-libraries) for exports and contracts.

### Pinned dependencies

The minimal package model is **vendored paths pinned by the consuming repository**.
Copy a dependency's Helix sources into `vendor/NAME/` and commit them with the
program. Import its entry file directly, for example
`{helpers: !import [vendor/helpers/main.yaml]}`. Internal imports remain relative
to that entry file, so preserve the dependency's directory layout and vendor its
transitive dependencies too. Two dependencies may keep different versions in
separate directories; canonical file paths determine module identity.

Keep an `UPSTREAM.md` beside each dependency recording its source URL, exact commit
(or release plus a content checksum), license, entry file, and any local patches.
This file is human-maintained provenance, not a runtime manifest. The committed
source bytes are the pin; recording a revision alone does not fetch or verify them.
To update, replace those sources from the chosen upstream revision, review the
source diff and license, update provenance, run the consuming program's tests,
and commit the changes together. Avoid mutable branches and absolute import paths.
No dependency download, registry lookup, or Git executable is needed to run a
vendored program. Copying the whole program directory preserves its dependencies;
copying just the main file or emitted state need not.

`tests/cases/import_vendored.yaml` is a runnable example; the `imports` suite also
checks relocation, independent versions, and failure when a dependency is absent.
The embedded `std:` library is pinned separately by the Helix executable version.

## Checking programs

Plain `check` reports `unbound` for an explicit reference or named call whose
lexical starting name is absent. It shares runtime lexical lookup, preserving
exact dotted bindings and function captures; primitive type references and
registered builtin call heads remain valid. It never executes source. It links
imports exactly as `run` does (relative to the checked file, or the working
directory for standard input), reading module files but evaluating nothing, so
a missing or forbidden module is an `import` diagnostic even where unreached.
A dotted name through a literal map or a linked module resolves to the written
declaration it denotes; whether a computed or parameter value contains a member
is not inferred. Literal payloads and parameter-name declarations are not
expressions. LSP diagnostics use the same check and source locations but open no
workspace files, so editor calls into imports stay unchecked.

`check --strict` accepts a single explicitly annotated scalar function in a restricted
fragment of integer, float and boolean parameters, literals, arithmetic, comparisons,
boolean operations and `if`. It fails on unsupported expressions, unresolved type
obligations and diagnostics. Its source-local conclusion is annotation compatibility
conditional on successful evaluation; it does not establish termination, absence of
arithmetic faults, or a formal proof of evaluator correctness. Imports, nested functions,
computed calls and unannotated parameters are outside this fragment. With
`check --strict --function NAME`, select a root module function and its reachable
local scalar functions and constants; unrelated module entries are not analyzed.
The report lists checked functions, their declared and inferred type evidence, and the
locations and inferred results of supported calls only on success. Its report has
`mode: strict-scalar` and the `check --complete` status vocabulary: `error` with
diagnostics, otherwise `incomplete` while any `unchecked` entry remains, otherwise `ok`;
both failures exit 1. Use ordinary `check` for broader diagnostics.

Plain `check` also runs a small non-executing type check over literals, annotated parameters, arithmetic, comparison, boolean forms, `if`, `let`, structural maps and sequences, constant-key record `get`/`set`, builtin calls, calls of named functions (including functions of linked modules, checked against their declared signatures; findings inside a module's own bodies belong to checking that module) and literal annotation expressions (including `record` and `with_field`). It traverses computed call heads as well as operands, so annotated inline function bodies and nested `type_time` regions are checked even when the call target itself is unproved. Literal data remains opaque. Each builtin call is checked against the `types` prototype `helix builtins NAME` reports for it: operands of eagerly evaluated builtins are arguments of its parameter types, and the call has its declared result. Forms that control their own operands check them by their own rules: `if` and `cond` tests are booleans, and a function that `call`, `map`, `filter`, `fold`, `until`, `try`, `vm` or `refine` invokes is checked against the arguments it receives and the result it must return. Where a prototype only bounds the result, the operand types refine it: `concat` of strings is a `string` and of lists a list of their joined element types, `slice` keeps its input's type, `list` and `append` join their item types, `finally` has its expression's type, `call` its callee's result, and `try`, `fold` and `until` join the expression, initial value or state with the handler, callback or step result. It checks explicit `expect(value, type)` annotations, annotated function bodies against their declared results, call arguments against parameter types, and `type_time` regions for effectful execution. Every written function parameter annotation is inspected even when the function is uncalled; supported declarations are validated, and unsupported declarations receive an explicit `unchecked` obligation. Constructing or returning a function does not execute its body; invoking a visible function does. A callee without a known signature (a computed value or an unannotated parameter) leaves its arguments as an `unchecked` obligation, while `pure_function_of` retains its stronger transitive contract. A mismatch whose types share no value, or an `effect` inside a region, is a `type` diagnostic. An encountered obligation that may or may not hold is listed in the report's `unchecked` list and does not fail the check. Literal data is not executed and creates none. The LSP shows only definite errors.

Structural map inference retains known fields even when a sibling expression is unknown. Every written field is present; unknown field types remain `any`. Required fields with incompatible types or missing required fields establish definite failure, while incompatible optional fields may overlap by omission. `get` yields the element type of a `list_of` (whose index must be an integer), the value type of a `map_of`, or a record field's type, joined with the default's type when one is passed; `keys` and `values` list a map's key and value types or a record's field names and field types. Records are closed, so a constant-key `get` of an undeclared field without a default is a definite `type` diagnostic, and a record is below `map_of(V, K)` when its field names fit `K` and its field types fit `V`. Dynamic record keys, unsupported callbacks and `!literal` data remain outside this structural fragment.

Sequence inference combines element types, retaining `any` for unknown elements. `map` and `filter` check list inputs and visible callback signatures without executing callbacks or specializing their bodies. `map` retains the callback's declared result type; `filter` retains the input element type and checks for a boolean callback result. Empty sequence inputs skip callback obligations, matching execution. Only a directly written nonempty sequence establishes that a callback must run: incompatible signatures on lists of unknown length remain `unchecked`. Scalar callback names remain string values; use an explicit reference to a function. Unannotated or computed callbacks retain unresolved obligations.

Strings up to 256 UTF-8 bytes retain their exact literal type, allowing plain `check` to reject a misspelled constant against a literal or enum annotation. Longer strings widen to `string`. Sequences retain at most 32 type alternatives, collapsing adjacent repeats. Inferred type trees use the same 4096-node limit as annotation shapes, with field names and direct literal strings limited to the runtime value-size budget. Collection and function-signature construction account for expanded child types before retaining them, so compact alias graphs cannot expand into unbounded inferred trees. Oversized collections widen to `list` or `map`; other oversized results remain unknown. Widening still checks child expressions and reports unresolved obligations where a contract cannot be proved. These are analysis precision limits, not total process-memory limits or changes to execution semantics.

Annotation aliases follow explicit `!ref` lookups without executing them; scalar strings remain literal type names even when a binding has the same spelling. Safely materialized malformed declarations, including unknown literal type names, produce structured `type` diagnostics at the annotation expression. Computed annotations outside this fragment remain `unchecked`; the checker does not evaluate arbitrary expressions or execute predicates to decide them. Cycles, more than eight constructor levels, expanded descriptors beyond 4096 values/keys, or expanded strings beyond the runtime value-size limit remain unchecked. Memoized alias resolution prevents repeated source expansion; the descriptor budget also bounds the work passed to the shared type parser. These limits affect analysis only, not runtime type semantics. All independent annotation obligations in the written source are visited; a failed declaration or value does not stop checks of sibling annotations. This is bounded static analysis, not a promise to compute every terminating type-time expression. Plain `check` preserves its versioned `mode: static` report (`status: ok` or `error`, `diagnostics` and `unchecked`), rather than emitting an evaluated VM root. Exit codes are 0 without definite errors, 1 with diagnostics and 2 for usage or input-file failures; a zero exit does not discharge listed `unchecked` obligations. `check --complete` emits the same report with `mode: static-complete` and fails with `status: incomplete` (exit 1) while any `unchecked` or `exhausted` entry remains; a zero exit settles every check of this fragment, not runtime failures outside it such as missing keys or arithmetic errors.

**Inference and guarantees.** Annotations are never required: an unannotated parameter has no static type (`any`), and an unannotated function result is inferred from its body, so a caller sees a precise result without a declaration. A declared annotation always wins over inference and remains enforced at run time. Each obligation the checker creates has one of three outcomes: `diagnostics` (the types share no value, so the program certainly fails when the obligation is reached), `unchecked` with kind `unchecked` (an encountered obligation is outside the fragment or only possibly satisfied), or `unchecked` with kind `exhausted` (an analysis bound was hit: the 4096-node shape budget, value-size budget or constructor depth; the result is treated as unknown). A clean report guarantees only that no definite mismatch exists in the fragment; it does not discharge `unchecked` or `exhausted` entries, prove termination, or prove run-time success.

Static checks also report `warnings` for executable-looking forms inside `!literal`:
these forms are data, and the warning does not change status or imply an error.

`./manage.py check --evaluate FILE` (or `helix check --evaluate FILE`) evaluates the current pure language and collects independent errors across sequence entries in order and mapping fields by canonical key, deduplicating failures reached through multiple dependents. It uses the same annotations, evaluator, and import policy as `run`; it does not enter type time or statically analyze uncalled function bodies or unchosen branches. Output includes `mode: check`, with `root` on success or an `errors` list on failure. Only errors raised inside explicit `type_time` regions carry `phase: type`; repeated failures of the same dependency are deduplicated within each phase. Exit codes are 0 for success, 1 for program errors and 2 for usage or input-file failures. Successful ordinary-data roots retain the YAML round-trip contract; function/machine roots use the named inspection contract.

## Shapes, machines and drift

A shape is a type that can be extended. It is an ordinary type value: functions, collections, every type constructor, `rec`, annotations, membership, subtyping and `eq` accept it and keep its fixed values and constraints (`types_shape_first_class`). `with_field` is record-only because a shape grows with `extend`, and `std:proof` answers `unknown` for shapes, which the type core excludes. `!shape [name, record_type, values?]` declares one; `!extend [!ref name, !ref parents, !ref own_record, !ref values]` and `!from_parents [!ref name, !ref parents, !ref values]` build children. Parents contribute fields and fixed values in order. Where parents disagree on a field declaration or fixed value, the merge raises a `conflict` error naming both sources unless the child resolves it. A redeclared field must be a subtype of every parent's declaration. One merge reports every conflict at once: `data.conflicts` lists each as `{field, sources, message}` in field order, and the error message is the first entry's plus a count of the rest. A value that does not fit its field's type is a `type` error whose violations carry `declared_by` and `supplied_by`; the message names whichever of them is another shape, and the error blames the child's own value or redeclaration that caused the misfit. Lists and maps are never merged: a child takes them whole or conflicts. `!constrain [!ref shape, !ref fn]` adds a whole-record predicate (cross-field invariants); constraints are unioned across parents, the descriptor's `constraint_sources` names the shape that added each one, and a failure is a `type` violation at `/` whose `added_by` names that shape. Adding a constraint is declaration-only and marks the returned shape unfilled until `realize` checks it, even when the input was concrete or the new predicate would pass. The original shape remains unchanged. Use `realize(constrain(shape, predicate))` before planning with the new shape. `constrain` requires a function immediately. A shape descriptor may omit `constraints` or provide a list of functions with one `constraint_sources` name per function (omitted, the shape itself is the source); a malformed list or non-function item is a declaration error, including during `subtype(t, any)` and membership of an empty collection. Valid predicate bodies remain deferred until membership or realization reaches them. Rebuild malformed descriptors with `constrain`; use an empty list or omit the field when there are no constraints.

`!realize [!ref shape]` fills defaults and checks fixed values against the declared types. A shape with required fields still unfilled is `unfilled`: realizing it raises an `unfilled` error whose `data.missing` lists each field and `required_by`. Every shape records provenance: for each field, the declaring shape (`type`) and where the value came from (`value`, e.g. `default of X`), so "who set this" is answered from state. Each valued field also carries `value_kind: explicit` or `value_kind: default`; this discriminator determines fixed-value semantics, independently of shape names and display labels. Older valued descriptors without this discriminator must be rebuilt from their declarations; the runtime rejects ambiguous or malformed kinds instead of inferring them from labels.

A child's explicit value wins over an merged default. Equal merged values retain an explicit fixed-value obligation if any parent supplies one, regardless of parent order. Merged declarations must agree exactly, including defaults and captured predicates. Among competing explicit values (or defaults when none is explicit), the selected representation must also agree exactly: `1` versus `1.0`, signed zero, nested differences and distinct captures can change a predicate's result despite language equality. Such ambiguity raises `conflict` in either parent order. Resolve value ambiguity with an explicit child value; resolve declaration/default ambiguity by redeclaring the field. An explicit value still takes precedence over a language-equal realized default without requiring matching representations. Fixed-value membership continues to use language equality. Different merged
defaults are conflicting field declarations; resolve them by explicitly
redeclaring the field and supplying a valid value or default. For a defaulted field without an explicit fixed value, membership only
checks the field's type: it may be absent or contain a different valid value. Realization fills an absent defaulted field; membership never fills
it. `shape_defaults` covers this distinction. For collection overrides, use
`concat` to explicitly append lists or `std:map.merge` to explicitly merge maps
before supplying the child value. Map merge is shallow and right-biased; neither
operation happens implicitly during parent merging (`shape_collection_overrides`).

Shape membership (`is`, `expect`, and `violations`) checks the closed field schema (including field refinements), then every explicitly fixed value (the field must be present and equal; values realization filled from a default are not pinned), then each whole-record constraint on the checked map; constraints run only when the earlier checks pass. A realized shape's `values` are members of it (`types_shape_membership`). As a subtype, a shape is below a record with fitting fields, and below another shape only when it also pins every value and carries every constraint of the other.

These operations answer distinct questions over the same shape:

| Question | Operation | Contract |
| --- | --- | --- |
| Is a supplied value allowed? | `is`, `violations`, `expect` | Closed fields, explicit pins and reached predicates; no default filling. |
| Can a declaration produce a complete valid configuration? | `realize` (`from_parents` also realizes) | Fill defaults, require missing fields, check values and constraints, mark concrete. |
| Is every admitted source value proved acceptable to another type? | `subtype` | Structural rules and conservative predicate identity; unproved relationships return false. |
| Which configured values differ from observations? | `drift`, `converge` | Compare concrete configured values; report/preserve extras and do not rerun predicates. |

A realized default `x: 7` can admit `{}` or `{x: 8}` while planning a change to `7`. Conversely, `{x: 7, extra: keep}` fails closed membership but produces an empty convergence plan. These distinctions are intentional; realization and membership share field/predicate checking, while planning shares the existing data-comparison policy.

Machine state is compared as data. `!drift [!ref shape, !ref actual]` returns `{missing, changed, extra}`; `!converge [!ref shape, !ref actual]` returns ordered `set` steps and is empty when all configured values match. Extra observed fields are reported in `drift.extra` but never produce removal steps. An empty plan is therefore not equivalent to membership in the closed record schema. Neither acts: applying a plan is a separate effectful step. The
[`std:provider` contract](HOST.md#resource-provider-contract) supplies an explicit reviewed
application lifecycle for provider callbacks; complete declarative machine
application remains future work. A `!secret [!ref ref]` handle (`{type: secret, ref}`) is the only value a `secret`-typed field accepts; inline strings are rejected.
Secret propagation rule: execution never holds secret plaintext. The handle is the only
representation inside a machine, so snapshots, journals, inspection and diagnostics can
contain only it. The host resolves a handle outside the VM at dispatch, from caller
authority supplied again on every run or restoration, and replaces the captured output of a
secret-consuming effect with empty strings. No builtin dereferences a handle, so no
secret-derived value exists in execution data. Contract details: [HOST.md](HOST.md#opaque-secret-inputs).

Collection helpers used to build such data: `!list [...]` and `!dict [!ref k, !ref v, ...]` evaluate their arguments (plain strings in literal lists and maps are data, not symbols), `values` returns a map's values; `std:list.duplicates` returns repeated list members.

`std:convergence.compare(wanted, observed)` and `plan(wanted, observed)` own the
pure comparison and plan policy over maps. The public `drift` and `converge`
builtins check descriptor shape and concreteness and extract shape values before calling
these functions through the same evaluator. Planning does not rerun field or whole-record
predicates. Shape descriptors are ordinary data, and manually setting `concrete` is
not evidence of validation; use `realize` after editing a descriptor. The module reuses `std:diff`, treats
nested changes as whole-field replacements, and distinguishes absence from null.
Its collection passes and immutable map updates consume the caller's work/data
budgets; this migration does not add observation, application or disk recovery.

## Error kinds

`permission` (a denied file import), `effect` (a host input forbidden at type time), `import` (module loading or circular dependency), `parse`, `unbound`, `type`, `predicate` (a type predicate raised or returned a non-boolean), `conflict` (incompatible shape parents), `unfilled` (unfilled required fields on realization), `arity`, `cycle`, `overflow`, `divide_by_zero`, `missing`, `range`, `conversion`, `unsupported`, `depth` (syntax/value, call, dependency or import nesting), `limit` (work/data/graph or iteration budgets), `assertion` (failed `assert`), `promise` (an operation outside a promised machine's bounds or effect policy), plus any kind chosen by user code with `raise`.

An error may carry an advisory `hint` string naming the likely correction. Hints are derived
only from authoritative sources: the builtin registry, lexical scope, standard-module exports,
the members of the value actually reached and the tag syntax. Examples are a builtin used as a
value (`!ref add`), a name exported by a standard module that is not imported, a misspelled
visible name or map member, a module map used as a call actor and an unsupported tag such as
`!if`, a missing `get` key or index, swapped iteration operands, malformed `fn` parameters
and the likely structural cause of a YAML parse failure (an unclosed flow bracket, tab
indentation, an unquoted `: `, misaligned keys). `run`, `exec`, `check`, the LSP and
`try`-caught error values all carry the same hint. A hint never changes `kind`, `message`
or blame; match on `kind` and treat `hint` text as unstable guidance, not a contract.

Messages name the offending text, such as the tag, name, call actor or key. Type failures
state expected versus actual with a bounded excerpt of the value (`expected number, got
string "x"`); a builtin type failure names its argument (`` `add` argument 2: ``) and a form
names its operand (`` `if` condition: ``, `` `filter` predicate result: ``). Arity failures
name the declared parameters. Parse messages leave the position to the error's `line` and
`column`.

## Debugging and pure failed-run recovery

Function failures carry an optional `calls` list, ordered from the innermost call outward.
Each entry records the call-site `reference`, `line`, `column`, optional imported `file`,
and the function declaration's `function_line`, `function_column`,
and optional `function_file`. Call-site and declaration files are independent: a call
in the main program can invoke a function declared in an imported module. Missing
file fields refer to the main program; coordinates are 1-indexed. Use these fields
for navigation rather than parsing `message`. This includes callback, parameter-contract,
and result-contract failures. Errors caught with `try` have the same diagnostic fields.
Re-raising with `!raise [!ref error]` records the complete supplied error map under `cause`;
the new error blames the re-raise site and accumulates its own call chain. Repeating this
preserves each earlier cause, payload and location.

`./manage.py recover program.yaml` runs a pure program and, on evaluation failure,
adds a `recovery` string containing editable YAML source to the error state.
Save stdout to a state file, repair that string, then run
`./manage.py resume state.yaml`. A failed resume emits another recovery checkpoint.
Completed ordinary-data root-map fields become literal saved values; unfinished fields and fields containing functions or machines retain their original expressions. Completed ordinary-data siblings are not computed again. Other root
shapes restart as a whole. An unfinished function or iteration restarts from its
beginning: this is a pure recovery boundary, not suspended stack restoration.
Changes to inputs do not invalidate already completed fields; remove or restore those
fields' expressions explicitly when they should be computed again.

File-based checkpoints retain the original absolute `recovery_file` for relative
imports. Imported sources are reloaded and must still be available. Parse/link failures
have no executable checkpoint. Recovery uses the same result/error and object-inspection contracts as `run` and `check`.
Recovery applies only to the current pure evaluator; effectful retry will require the
complete continuation and effect-state contract in charter section 2.

## Resource bounds and confined loading

Each VM shares budgets across calls, iterations and error recovery: 2,000,000 evaluated node visits and 128,000,000 produced value units, with at most 1,000,000 units in any one value. A unit is a scalar/container/key plus the UTF-8 bytes of strings; nested values and memoized copies count again. Budget exhaustion is `limit`, not rejection of a value by a declared type. A graph, including imported code, has at most 100,000 nodes. Computed ordinary-data values obey the parser's graph-node cap so their results stay re-readable; map keys contribute text units, not graph nodes. Syntax and produced values have at most 64 nested containers; import chains at most 64 modules; active evaluation at most 512 nodes. These guards return `depth` or `limit` with source blame. The existing 200-call and 100,000-iteration limits still apply. Execution is iterative in both CLI and library use; suspended calls are explicit continuations rather than host call frames.

### Keeping evaluation work bounded

Use `helix find WORDS` to look up operations by purpose, for example
`helix find split` for literal fields or `helix find padding` for
`std:text.repeat(text, count)`. Prefer a single text operation over mapping a
callback across characters. For repeated record lookups, build a map keyed by
the record ID once with `std:map.index_by`, then use `get` for each lookup.
Keep only the needed fields in accumulators. Use `helix profile FILE --top 8`
on a representative input to locate hot source expressions before increasing
the workload.

When a binding cannot be shared, a callback can re-evaluate it on every
invocation. To compute an expensive value once explicitly, pass it as an
eager function argument before constructing the callback. For example, the outer function below
receives a precomputed lookup map and its inner callback reuses that value.

```yaml
!call
  - !fn
      - [lookup, keys]
      - !map [!fn [[key], !get [!ref lookup, !ref key, ~]], !ref keys]
  - !build_lookup [!ref records]
  - !ref wanted_keys
```

`helix sandbox ROOT FILE` (also `./manage.py runtime sandbox ROOT FILE`) loads the main file explicitly supplied by the caller and restricts all file imports to canonical paths below ROOT. ROOT `-` permits only embedded `std:` modules. Path traversal, sibling-prefix and symlink escapes are rejected as `permission` errors at the import argument, including transitive and uncalled imports. Ordinary `run` retains trusted loading. Library callers use `Vm::load_sandboxed(source, optional_file, roots)`; empty roots deny file imports. These permissions are host configuration and are never granted by program/state data.

This is an import capability boundary, not operating-system isolation: a host concurrently replacing directory ancestors can race path authorization. Arbitrarily large source files are read before evaluation limits apply, and these budgets are not a byte-exact heap quota. File writes, network and process effects use the [explicit caller grants](HOST.md#host-effects-and-explicit-grants). Recovery output is source data and conveys no permission grant.

Retained functions and machines can form deep object graphs even with shallow source. Cleanup releases those graphs iteratively on the dropping host thread, including during thread-local teardown; releasing them must not overflow the host stack. Programs retaining growing capture graphs can still use proportionate memory under the existing work and data budgets.

## Immutable machines and inspection

`!vm [!ref function]` requires a zero-argument function and returns a **ready** child without executing its body. The child retains the function's lexical environment and has independent memoization, limits and cycle guards. `!step [!ref child]` returns a new version after one engine transition. Retaining `child` preserves its original meaning; advancing two branches is independent. Stepping a finished, failed or signaled machine returns the same logical state. `!type [!ref child]` reports `vm`, also a primitive type for annotations and membership checks.

`!inspect [!ref child]` returns ordinary read-only data with `status`, current `location`, `continuations`, `environments`, `intermediate`, `active` cycle guards, `memoized` results, `limits`, `outcome` and a named `objects` table for code, functions and child machines. Source references contain `source` and a `path` list whose segments are string keys or integer indices. `[]`, `[""]`, `["a/b"]`, `["0"]` and `[0]` are distinct paths. Inspection performs no child execution. The named program object includes immutable source code with explicit call and reference forms; scalar quoting has no language meaning.

A result containing functions or machines is printed as an inspection graph:

```yaml
status: finished
root: {ref: object0}
objects:
  object0: # named function or machine, with readable references to other objects
    kind: function
    # code, lexical environment, program and location follow
```

Ordinary data retains its compact representation. An inspection graph keeps the normal `root` or `error` projection and places its named `objects` table beside it in the state envelope, so recursive lexical references stay finite and ordinary user keys cannot collide with metadata. It is **not a resumable file format**; loading this output yields ordinary data, not reconstructed functions or machines. Machines compare by logical execution state rather than allocation identity. Transition counts and continuation details are implementation details: wait for a status or observable condition rather than counting steps.

`helix run` prints the result or error by default and marks omitted inspection graphs
with `objects_omitted: true`. References in that view can be resolved with
`helix run --details FILE`, which includes the object table.

Successful `expect`, function parameter and result checks add optional `annotations` evidence
beside the ordinary state projection and in machine inspection. `helix run` omits it by default
(reporting `annotations_omitted: N`); pass `--annotations` to include it and the object table. Each entry records its
kind, target source reference, governing declaration's source reference and original code,
evaluated type, and checked value; ordinary values are not wrapped or changed, and retained
machine versions keep their own histories. Ordinary data is exact; runtime functions and machines
are summarized by kind, location or status with `runtime_values_omitted: true`, without traversing
captured environments or continuations. The retained prefix uses at most 16,384 value/string-byte
units (or the smaller configured per-value budget) and the existing nesting limit;
`annotations_truncated: true` marks omitted later evidence without failing the computation.
This is inspection evidence, not executable restoration: data-only types round-trip through a
`!literal` root, while predicate functions and machine graphs require their original sources.

The Rust API has the same semantics: `Vm::step(&self) -> Vm`, `Vm::inspect()`, and `run(&mut self)` over the same transitions. The dispatcher represents calls, iteration progress, annotations, pending refinement predicates and cleanup explicitly. Nested child advancement uses the same iterative scheduler. See `tests/cases/vm_parent_child.yaml` for a parent that retains an earlier child, inspects both versions and independently finishes two branches. Executable disk snapshots and restoration validation use the separate versioned format described below. Machine promises enforce bounded reversibility as described below. Explicit host effects are described below.

## Evaluated-value source evidence

The Rust API `Vm::evaluated_values()` returns ordinary data with `values` and
`truncated` fields, independently of errors and machine inspection. Each row
associates a completed expression's value with its source-qualified `location`,
`line`, and `column`. This includes computed function-body results and local
iteration results; later evaluations of the same source expression replace its
earlier retained result. References retain the producing expression's evidence,
not a separate history of every lexical read. Equal values at different source
locations remain distinct rows.

Evidence has a separate 16,384-unit cap (also bounded by the machine's value-size
limit). If a row cannot fit, `truncated` becomes true and earlier evidence remains;
this is the latest **retained** value per expression, not an execution trace or
complete per-occurrence dataflow. Functions and machines become shallow ordinary
summaries with `runtime_values_omitted: true`; evidence never retains their live
captures or continuations. Value equality, ordinary output, and execution budgets
retain their existing semantics. Executable snapshots persist this evidence and
validate its source locations and storage accounting on restore. Version 1 states
migrate with empty evidence because it was not recorded by that runtime.

## Machine promises

`!promise [durable, [reversible]]` constructs a first-class promise type.
Its ordinary-data descriptor is `{type: promise, name: durable, requires: [reversible]}`.
Requirements may include other promise descriptors, composing their named
obligations. Requirements also accept `{effects: [operation, ...]}`. Every list
applies, so composition intersects the permitted operations; an empty list forbids
all effects. Admission and restoration check completed history and pending work,
and transitions reject prohibited requests before host dispatch. Effect permissions
never grant authority to a target. Unknown behavioral requirements are rejected.
Names alone do not establish membership.

`!with_promise [machine, promise_type]` returns an independent machine version
with that promise attached. For `reversible`, admission checks complete snapshot
representability. Every subsequent transition preserves representability or stops with a bounded
promise error and the previous continuation. The original machine remains usable.
Promise types work with annotations, `is`, `expect` and `subtype`; a composed promise
includes its declared parents and every promise type is a subtype of `vm`.
Snapshots preserve attached obligations. The Rust API accepts the same descriptor
through `Vm::with_promise(Yaml)`.

The `reversible` behavioral contract covers bounded execution, explicit interruption inputs,
and communication inside a coordinated promised system. Arbitrary host dispatch
and direct `Vm::resolve_effect` remain refused: an externally completed action
cannot be rolled back if its reply exceeds the serialization budget.
Independent-error checking is also refused on promised machines. Ordinary
machines retain their existing effect and checking contracts. Promises do not
grant authority, encrypt ordinary data, undo effects outside their system, or
automatically invalidate memoized results after source edits.

### Communication between promised machines

`PromisedSystem` owns named promised VM versions and their committed delivery
receipts. The complete system is the restoration boundary: both participants and
communication history rewind together. Restoring just a client cannot rewind a
server that continues outside that snapshot.

A sender yields `!effect [peer_send, {to: server, value: DATA}]` and the
receiver yields `!effect [peer_receive, {from: client}]`. Their explicit
participant names must match. A rendezvous resolves the sender with `null` and
the receiver with the sent ordinary value, recording both request identities.
Both new machine states and the receipt are checked for serializability before
publishing the new immutable system version. Rejection leaves the previous
system intact; there is no partially committed delivery.

The Rust API `PromisedSystem::deliver(sender, send_id, receiver, receive_id)`
requires the expected request IDs. Repeating an already committed delivery is a
no-op within that system history. The receiver may compute a result and send it
back in another rendezvous. A checkpoint between request acceptance and reply
therefore retains the server's progress without repeating the accepted request.
Retained system branches remain independent.

`./manage.py runtime system-snapshot system.yaml --steps N` creates a joint
checkpoint from `{participants: {name: SOURCE_STRING, ...}}`. Each source is
explicitly admitted with the reversible promise. `system-restore checkpoint.json`
continues the aggregate; `--steps N` emits another checkpoint. Source files are
not needed after the initial checkpoint. The deterministic round-robin scheduler
persists its cursor and shares progress among runnable machines and matching
rendezvous. An unfinished, nonfailed system with no available transition reports `blocked`,
not success; terminal systems retain `finished` or `error`.
The ordinary state report contains `status`, `machines`, and `delivery_count`.
The versioned joint format is separate from a single-machine execution snapshot.
The aggregate is bounded to 128 participants, 100,000 delivery receipts and a
limited serialized size, including its trailing newline. Receipt history is
retained with participant effect outcomes and validated for consistency on
restore. `PromisedSystem::signal(name, event)` and `resume_signal(name)` retain
interruption state within the same aggregate; an interrupted participant cannot
rendezvous until resumed. Extracting a participant does not create a new valid
communication history from already completed peer effects.

This implements a coordinated local execution boundary, not a network transport
or independent checkpoint protocol between remote processes. Communication with
an unpromised external system still requires the existing host effect contracts.

## Executable disk snapshots

`./manage.py runtime snapshot program.yaml --steps 20` emits a versioned
executable checkpoint. `./manage.py runtime restore checkpoint.json` runs it in a
fresh process; adding `--steps N` saves another checkpoint after at most N
transitions. Block YAML is the canonical spelling written for the current version 5. The loader accepts that
and the JSON flow spelling earlier checkpoints used, within snapshot byte, object and
nesting budgets; anchors, aliases and tags are refused. Mapping presentation order has no execution meaning. Existing `step`/`inspect` documents
remain observational, and `resume` still means pure source recovery. Without
`--steps`, restore follows `run` exit statuses: only finished execution succeeds.
Saving a valid unfinished checkpoint succeeds; a saved error state still exits 1.

The snapshot embeds linked representation graphs, source-qualified path
references, captured environments, intermediate values, pending continuations,
iteration and predicate progress, phase/memo state, resource budgets, annotation
history, nested machines and effect outcomes. Restoration neither reparses
function source nor opens imports. Object-table names express sharing within a
snapshot and are not operating-system addresses. Source locations are preserved
from the embedded graph. A live parameter's `environment` argument values can be
edited; doing so branches the computation. Completed memoized work is retained,
so editing source alone does not invalidate dependent completed work.

Restoration requires the matching runtime package version and rejects unknown
formats, fields, references, cycles, invalid graph topology and out-of-bounds
continuations. Compatibility fixtures live in `tests/fixtures/snapshots/`.
Version 1 execution documents migrate with empty promise and evaluated-value
evidence fields; their existing continuations are preserved. Version 1 and 2
documents migrate their error records with no `hint`; versions 1–3 drop the removed
error `path` strings. Ordinary inspection
and pure recovery documents are rejected. Future incompatible schema changes require a
version increment and an explicit migration or rejection path. Snapshot budgets
include a byte limit, 100,000 shared objects and 128 codec levels; these supplement existing
execution limits. Exceeding a snapshot budget fails saving without changing the
machine. The snapshot, restore, system-snapshot and system-restore CLI commands
also limit the size of each source, manifest or checkpoint input while reading it,
including stdin. Promised machines enforce these bounds at admission and transitions;
source edits do not invalidate completed work. Retained provenance records prior
execution, not proof that an externally edited value arose from it. Secret-safe
serialization of arbitrary ordinary data remains outside this contract.

`./manage.py runtime dependencies FILE` reads a snapshot or effect journal without
running it and reports `helix.dependencies.v1`. An effect can only come from a written
`effect` or `http_serve` call, so the report scans every embedded program. This
includes code that already ran, so the result is an upper bound, not an exact
set. Each operation is classified, and the strongest class applies. `closed` means
no effect can be requested. `bound` means every operation reads or writes a
declared resource that the destination grants afresh: files, environment,
standard streams, clock, randomness, HTTP origins, SQLite, SSH files, listeners
and peers. `open` covers `command`, `ssh_command`, computed operation names and
operations without a standard contract. A grant for these cannot enumerate what
they use. `snapshot --effects OPS` or `perform --effects OPS` (comma-separated,
`''` for none) attaches the promise `{effects: [...]}`. It narrows the report and is
enforced by admission, restoration and every transition. The report says
`enforced: true` when the attached promises alone guarantee its class, and lists
operations that are written but forbidden under `refused`. A bound requirement
copies neither a resource's contents nor future observations of it. Evidence:
`dependency_closure`.

A snapshot is executable input. Its data carries no host grants. Restoring and
running yields pending effects without applying them; a caller must supply a
fresh authorized host. Completed outcomes stay completed. An externally started
operation whose reply was never recorded is uncertain, and must not be blindly
replayed merely because its VM request is still pending.
