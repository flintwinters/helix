# Technical debt

## Static type checking (`src/tooling/analysis/body.rs`)

- `check --complete` rejects only listed obligations: unsupported expressions that create no
  obligation (literal data, some computed calls) stay invisible to it.

## Test environment

- `./manage.py test --suite effects` fails on HEAD `371f167` in this environment: a `perform
  --allow-read` run times out after 10s, and one rerun hit `PermissionError` on an
  `runtime/http-*/progress-1.yaml` fixture. Cause not yet diagnosed.
- The `speed` instruction pins match the exact `platform.platform()` string, which includes the
  kernel release, so a routine kernel upgrade silently retires the gate (pinned on
  `7.3.0-10`; this host now runs `7.3.0-11` with `perf_event_paranoid=4`, so nothing is enforced).
