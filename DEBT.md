# Technical debt

## Static checker disagrees with or duplicates the runtime (`src/tooling/analysis/`)

- `type_constructor` (`body.rs`) re-encodes the descriptor constructors that
  `std/type_descriptor.yaml` owns (`structural` shares the type-only ones with builtin
  prototypes), so a new constructor must be added there by hand or it becomes unchecked.
  A third encoder, `search_type`, mirrors `src/builtins/typing`.
- Builtin knowledge is hand-listed by name, untied to the registry's `Evaluation` classes:
  `strict` (`source.rs`, scalar builtins and `integer|float|boolean`), `infer_call` (~25 arms),
  `eval.rs` engine dispatch and `snapshot/validate.rs` (`map|filter|each|fold|until`).
- `strict()` (`source.rs`) is a ~125-line walk with six parallel accumulators; its scoping and
  form-position logic is copied in `analyze` and `literal_warnings`, and `analyze`'s `fn`
  detection skips the shadowing check that `strict` performs.
- CLI forms live in three hand-synced tables (`tooling/cli.rs`, `main.rs`, `tooling/help.rs`);
  flag order is enumerated per form and `--strict --complete` cannot combine.

## Runtime robustness (`src/`)

- Edited snapshots are an explicit input class, yet many internal invariants are `unwrap`/
  `unreachable!`/`expect` rather than `HelixError`: `eval/annotations.rs` (row `location`/`value`
  lookups), `eval/atomic.rs` (policy lookups, `Request::Atomic` shapes), `vm.rs` (`evaluator`
  unwraps, `take_child`), `graph/scope.rs`. `snapshot/validate::next` covers only some of them;
  which are reachable from a crafted snapshot is unmeasured. Fuzz restore to find out.
- `http_serve` is special-cased inline in `eval.rs`'s `Apply` arm (re-extracts options with
  `unwrap`, passes the site as fake argument nodes) instead of living with the effects.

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

## Standard library coverage

- `std:http` `route`/`dispatch` (contract in HTTP.md) and `std:source` `code_at`/
  `enclosing_functions` have no direct test references; indirect coverage unverified.
- `std:text.regex` is a contract-free alias of `regex_find` (charter §12 consolidation candidate).

## Test and tooling infrastructure

- Contract checks in `tooling/checks_{static,interactive,inspection,find}.py` compare with Python
  `assert` (≈180 in `checks_static.py`), and `checks_interactive.py` does a golden comparison in
  Python, contrary to "comparisons are written in Helix with `std:test`". These modules are tests
  housed in `tooling/` and dispatched by a hardcoded name set in `tests/suites/contracts.py`.
- `tooling/test_policy.py` re-encodes planning/rerun rules that `tooling/test_policy.yaml`
  states (e.g. rerun of `golden`/`robustness` after `standard_library`); changes must be made
  twice. Unclear whether this duplication is deliberate independent validation.
- `tests/programs/facts_observe.yaml` is referenced only by prose in LIBRARY.md; no suite runs it.
- Three overlapping YAML loaders (`test_policy.ReportLoader`, `source_format.SourceLoader`,
  `test_runner.load_yaml`) plus ~25 raw `yaml.safe_load` calls; duplicate keys are rejected only
  in some paths.
- `cargo clippy --all-targets`: ~200 warnings, dominated by 131 `result_large_err` (the
  `Err` type is large, so every `Result` is), and 31 collapsible `if`s.
