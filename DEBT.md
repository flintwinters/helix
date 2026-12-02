# Technical debt

## Static checker disagrees with or duplicates the runtime (`src/tooling/analysis/`)

- `lt`/`le`/`gt`/`ge` check each operand against `union(integer, float, string)` independently
  (`body.rs` `infer_call`), so `!call [lt, "a", 1]` passes `check --complete` with no obligation
  though it always faults at runtime (`src/builtins/number.rs` only orders same-kind pairs).
- `type_constructor` (`body.rs`) re-encodes the descriptor constructors that
  `std/type_descriptor.yaml` owns; it already lacks `default` and `secret`, which fall to
  `_ => None` and become unchecked. A third encoder, `search_type`, mirrors `src/builtins/typing`.
- `prototype` (`body.rs`) translates builtin `types` strings via the hand-written `find::Ty`
  parser and `panic!`s on any shape besides `number`/`type`/names/`union`/`list_of`; only a unit
  test guards adding a builtin whose prototype uses `map_of`, `optional` or `function_of`.
- Builtin knowledge is hand-listed by name, untied to the registry's `Evaluation` classes:
  `strict` (`source.rs`, scalar builtins and `integer|float|boolean`), `infer_call` (~25 arms),
  `eval.rs` engine dispatch and `snapshot/validate.rs` (`map|filter|each|fold|until`).
- `check --strict` reports `status: incomplete` for definite errors and `mode: strict-scalar`;
  LANGUAGE.md documents neither (plain/`--complete` use `error`).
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
- `snapshot/validate.rs` repeats the `AdvanceChild` answer check, and decides "needs an answer"
  by a negative `!matches!` list of `Request` variants, so a new variant silently needs one.
- `http_serve` is special-cased inline in `eval.rs`'s `Apply` arm (re-extracts options with
  `unwrap`, passes the site as fake argument nodes) instead of living with the effects.
- `Graph::segments` linearly scans each parent's children to find a child's key/index, making
  `location()` O(depth × fanout); annotation and error locating over wide nodes is quadratic.

## Promised systems (`src/vm/peers.rs`)

- Each `deliver` clones the system, revalidates every receipt and serializes the whole system to
  pretty JSON then re-parses it only to enforce budgets, so delivery N costs O(N × system).
- It keeps a second snapshot format (JSON `helix-promised-system`) and its own copy of
  `MAX_BYTES` (also in `snapshot.rs`); `snapshot` rejects `>=` but `restore` only `>`.
- Errors are bare strings ("unknown participant", "invalid sender") with no machine, delivery
  index or fix, below the project's error contract; receipts are read as untyped JSON.

## Host effects (`src/vm/effects/`)

- Outbound `http` runs curl with `CommandPolicy::default()` and literal `--max-time 8`,
  `--max-filesize 1048576` (documented, but unconfigurable). The 1 MiB body cap plus the appended
  `\n%{http_code}` can exceed the 1 MiB output limit, so a body near 1 MiB faults as `resource`.
  The 1 MiB limit appears as `LIMIT`, `RESULT_LIMIT`, a literal and ~8 hand-written messages.
- `worker_host` (`http.rs`) copies `EffectHost` field by field with `..default()`; a new grant
  added to `EffectHost` is silently denied to HTTP workers.
- SSH `close_all` runs `ssh -O exit` via bare `std::process::Command` (no timeout, process group
  or cancellation; result discarded). `ConnectTimeout=10`/`ControlPersist=30s` are undocumented.
  `known_hosts`/`identity` paths are not checked for whitespace or `%` before going into `-o`.
- Local `file_write` truncates in place after a canonicalizing check (non-atomic, symlink-swap
  window), unlike the staged and renamed `ssh_file_write`.
- Small duplications: the cancellation check (×3), `command::Control` literals (×3), `object()`
  (`ssh.rs`/`host.rs`), `/dev/urandom` reads (×2); std:ssh `tools`, the Rust remote scripts and
  HOST.md each list required remote tools separately.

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
- `tooling/syntax_migration.py` (+ `runtime migrate-syntax`, `quality migration-audit`, a
  tests/README section) remains although legacy syntax no longer executes; decide whether to retire.
- `tests/programs/facts_observe.yaml` is referenced only by prose in LIBRARY.md; no suite runs it.
- `.github/workflows/test.yml` triggers only on `workflow_dispatch`, so its "Fast regression
  contracts" step (`if: … != 'workflow_dispatch'`) can never run.
- Three overlapping YAML loaders (`test_policy.ReportLoader`, `source_format.SourceLoader`,
  `test_runner.load_yaml`) plus ~25 raw `yaml.safe_load` calls; duplicate keys are rejected only
  in some paths.
- `cargo clippy --all-targets`: ~200 warnings, dominated by 131 `result_large_err` (the
  `Err` type is large, so every `Result` is), and 31 collapsible `if`s.
- `runtime/` holds 28 GB across ~290 entries, including stale November artifacts
  (`manage.before.py`, `stage-imports.patch`, checkpoint dirs) owned by another uid; nothing prunes it.
