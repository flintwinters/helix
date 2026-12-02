# Technical debt

## Static type checking (`src/tooling/analysis/body.rs`)

- Plain `check` never links imports, so dotted calls into imported modules (`std:*`) have no
  static type and their arguments are unchecked. Resolving them needs a non-executing static
  link (`src/link.rs`) feeding `Graph::named_node`.
- Builtin prototypes are monomorphic (`concat` returns `string | list` even for two lists of
  integers), so results through polymorphic builtins lose element types.
- `check` has no mode that rejects unknown types outside the `--strict` scalar fragment.
- Unchecked-obligation counts across `std/` and `tests/` are measured only by hand; there is no
  routinized coverage report to show progress.

## Test environment

- `./manage.py test --suite effects` fails on HEAD `371f167` in this environment: a `perform
  --allow-read` run times out after 10s, and one rerun hit `PermissionError` on an
  `runtime/http-*/progress-1.yaml` fixture. Cause not yet diagnosed.
- `speed` needs `perf` instruction counters; it fails where `kernel.perf_event_paranoid` > 1.
