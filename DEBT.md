# Technical debt

## Static type checking (`src/tooling/analysis/body.rs`)

- `check --complete` rejects only listed obligations: unsupported expressions that create no
  obligation (literal data, some computed calls) stay invisible to it.

## Test environment

- An effects-suite rerun once hit `PermissionError` on `runtime/http-*/progress-1.yaml`; it has
  not reproduced in six later runs. The only candidate found is a stale `drwx------`
  `runtime/http-8b58tcez` owned by another uid (1004, like the rest of `runtime/`); no suite
  code globs those directories, so the path that read it is unknown.
- The `speed` instruction pins match the exact `platform.platform()` string, which includes the
  kernel release, so a routine kernel upgrade silently retires the gate (pinned on
  `7.3.0-10`; this host now runs `7.3.0-11` with `perf_event_paranoid=4`, so nothing is enforced).
