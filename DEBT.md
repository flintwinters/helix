# Technical debt

## Static checker disagrees with or duplicates the runtime (`src/tooling/analysis/`)

- `type_constructor` (`body.rs`) re-encodes the descriptor constructors that
  `std/type_descriptor.yaml` owns (`structural` shares the type-only ones with builtin
  prototypes), so a new constructor must be added there by hand or it becomes unchecked.
  A third encoder, `search_type`, mirrors `src/builtins/typing`.
- Builtin knowledge is hand-listed by name, untied to the registry's `Evaluation` classes:
  `strict` (`source.rs`, scalar builtins and `integer|float|boolean`), `infer_call` (~25 arms),
  and `eval.rs` engine dispatch.
- `strict()` (`source.rs`) is a ~125-line walk with six parallel accumulators; its scoping and
  form-position logic is copied in `analyze` and `literal_warnings`.
- CLI forms live in three hand-synced tables (`tooling/cli.rs`, `main.rs`, `tooling/help.rs`);
  flag order is enumerated per form and `--strict --complete` cannot combine.

## Ownership boundaries (`src/`)

- The runtime depends on tooling: the `source_parse` builtin (`builtins/data.rs`) calls
  `tooling::source::parse`. The parser view belongs below both.
- Value equality depends on the evaluator: `value.rs` calls `Function::free_bindings`
  (`eval/lexical.rs`), which builds a throwaway `Evaluator` to resolve names and keeps its own
  parameter-shadowing walk beside `graph/scope.rs`.
- `graph/http.rs` validates runtime `Function`/`Value` data inside the source-graph module.
- Every transition in `Vm::advance_with` (`vm.rs`) calls `snapshot::validate::next`, so
  continuation invariants needed by ordinary execution are owned by the restoration module.
  Move those checks to evaluator-owned validation shared with restoration; retain the check at
  transition time because edited continuations can produce incompatible results several steps
  after restore. Decoder-specific structural checks can remain with snapshots.
- `model.rs` declares state types with crate-visible fields while their behavior lives in `eval`,
  `vm`, `inspect` and `snapshot`, leaving state invariants unenforced at module boundaries.
- Machine promise semantics are owned by a builtin implementation: `vm.rs` uses
  `builtins/typing/promise.rs` to validate promises, decide whether effects are allowed and
  identify reversible machines; snapshot restoration and HTTP validation also call it. The
  builtin should construct and apply promises through a shared machine-promise contract, so
  changing a language adapter cannot independently change enforcement or restoration.
- The static checker parses builtin prototypes through `tooling/find.rs`'s `Ty::parse`
  (`tooling/analysis/body.rs::prototype`). That type belongs to the search query language,
  including its wildcard and source-matching conventions; a search syntax change can therefore
  break checker initialization or change its interpretation of builtin signatures. Put the
  shared written-type grammar below both consumers, keeping search matching policy in find.
- `vm/peers.rs` imports `snapshot::MAX_BYTES` for the promised-system envelope, although
  `snapshot.rs` owns the individual machine format and also uses that constant for its encoding
  budget. Changing the machine snapshot limit silently changes which coordinated systems can
  be delivered or restored. Give the system envelope an explicitly owned budget and preserve
  the separate per-machine checks.
- `Linker::scan` (`link.rs`) limits import-chain depth with `graph::MAX_NESTING`, which also
  limits nested syntax and values. These are separately documented resource bounds: changing
  the graph nesting limit silently changes accepted import chains while the linker's diagnostic
  still says 64 modules. Give import depth its own limit and derive its diagnostic from it.
- `tooling/snapshots.rs` uses `snapshot::MAX_BYTES` to bound both initial source input and the
  independently supplied reconciliation outcome, as well as restored snapshots; `tooling/peers.rs`
  also uses it for system manifests. A snapshot format budget change therefore alters unrelated
  CLI admission, including recovery inputs. Give each input boundary an explicit budget owned by
  its contract, while retaining the snapshot and system format checks on restoration.
- Type-time input recording (`eval/effects.rs::input_view`) converts machine values with
  `inspect::machine`, then stores that view in `type_inputs` and uses it for deduplication.
  Inspection presentation changes consequently alter retained dependency evidence and its
  equality, not just read-only output. Define the recorded machine-input representation and its
  comparison under the type-time evidence contract, sharing traversal with inspection only where
  their contracts actually coincide.

## Duplicated implementations

- Dotted-name descent exists twice: `Evaluator::walk` and `Graph::named_node` (exact-then-root
  selection plus member traversal through linked modules).
- Effect-capable actor names (`effect`, `http_serve`, `step`) and callback operand positions are
  hand-listed in `graph/effects.rs`, twice for the names, apart from the builtin registry.
- The `reversible` promise literal is built by hand in `tooling/peers.rs` (and an HTTP test).

## Runtime robustness (`src/`)

- Edited snapshots are an explicit input class, yet many internal invariants are `unwrap`/
  `unreachable!`/`expect` rather than `HelixError`: `eval/annotations.rs` (row `location`/`value`
  lookups), `eval/atomic.rs` (policy lookups, `Request::Atomic` shapes), `vm.rs` (`evaluator`
  unwraps, `take_child`), `graph/scope.rs`. `snapshot/validate::next` covers only some of them;
  which are reachable from a crafted snapshot is unmeasured. Fuzz restore to find out.

## Promised systems (`src/vm/peers.rs`)

- Each `deliver` clones the system, revalidates every receipt and serializes the whole system to
  pretty JSON then re-parses it only to enforce budgets, so delivery N costs O(N × system).
- It keeps a second snapshot format (JSON `helix-promised-system`) beside `snapshot.rs`'s.
- Errors are bare strings ("unknown participant", "invalid sender") with no machine, delivery
  index or fix, below the project's error contract; receipts are read as untyped JSON.

## Host effects (`src/vm/effects/`)

- Local file effects (`file_read`, `directory_list`, `file_write`, `sqlite`, static serving) check a
  canonicalized path and then reopen it by name, so a concurrent swap of a parent directory still
  escapes the root. A fix needs `openat2(RESOLVE_BENEATH)` from an opened root (Linux-only; it
  rejects absolute in-root symlinks that are accepted today), and SQLite opens its journal/WAL by
  name beside the database, so `sqlite` would also need a custom VFS.

## Test and tooling infrastructure

- Contract checks in `tests/suites/checks_{static,interactive,inspection,find}.py` compare with Python
  `assert` (≈180 in `checks_static.py`), contrary to "comparisons are written in Helix with
  `std:test`". These modules are dispatched by a hardcoded name set in `tests/suites/contracts.py`.
- Three overlapping YAML loaders (`test_policy.ReportLoader`, `source_format.SourceLoader`,
  `test_runner.load_yaml`) plus ~25 raw `yaml.safe_load` calls; duplicate keys are rejected only
  in some paths.
- `cargo clippy --all-targets` reports many `result_large_err` warnings (the `Err` type is large,
  so every `Result` is) and other lints that need individual review.
