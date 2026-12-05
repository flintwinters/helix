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
- `Vm::check` (`vm.rs`) merges a child's budgets, memo and evidence into the `Evaluator` field by
  field; a new accumulator is silently dropped. The merge belongs on `Evaluator`.
- `vm/peers.rs::resolve` writes the evaluator and `Vm::status` itself, a second effect-resolution
  transition beside `Vm::resolve_effect`.
- `graph/http.rs` validates runtime `Function`/`Value` data inside the source-graph module.
- `model.rs` declares state types with crate-visible fields while their behavior lives in `eval`,
  `vm`, `inspect` and `snapshot`, which is what permits the writes above.

## Duplicated implementations

- Dotted-name descent exists twice: `Evaluator::walk` and `Graph::named_node` (exact-then-root
  selection plus member traversal through linked modules).
- Effect-capable actor names (`effect`, `http_serve`, `step`) and callback operand positions are
  hand-listed in `graph/effects.rs`, twice for the names, apart from the builtin registry.
- The `reversible` promise literal is built by hand in `tooling/peers.rs` (and an HTTP test).
- `tooling/{snapshots,peers}.rs` repeat input reading (unbounded, though `stream::read_bounded`
  exists), error reporting and the 2,000,000 transition ceiling.
- Snapshot `MAX_DEPTH` is defined in both `snapshot.rs` and `snapshot/yaml.rs`.
- `std:search.text_matches` repeats `std:text.matches`.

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
