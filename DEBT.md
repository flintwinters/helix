# Technical debt

## Static type checking (`src/tooling/analysis/body.rs`)

- `check --complete` rejects only listed obligations: unsupported expressions that create no
  obligation (literal data, some computed calls) stay invisible to it.
- Unchecked-obligation counts across `std/` and `tests/` are measured only by hand; there is no
  routinized coverage report to show progress.

## Test environment

- `./manage.py test --suite effects` fails on HEAD `371f167` in this environment: a `perform
  --allow-read` run times out after 10s, and one rerun hit `PermissionError` on an
  `runtime/http-*/progress-1.yaml` fixture. Cause not yet diagnosed.
- `speed` needs `perf` instruction counters; it fails where `kernel.perf_event_paranoid` > 1.
