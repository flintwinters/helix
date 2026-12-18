# Helix

**A Rust runtime where programs, running state and errors are all
plain YAML you can read, diff and edit.**

## Why Helix

- **Execution is data.** Programs, results, paused machines and errors are YAML:
  read, diff, commit. Syntax is explicit (`!call`, `!ref`, `!literal`); strings are
  always literal; quoting and key order never change meaning.
- **Immutable, resumable machines.** Step = new machine; old versions keep their
  meaning. Versioned snapshots restore mid-execution (active calls, loops).
  Inspection YAML is read-only, not restorable.
- **Permissioned effects.** File, process, HTTP, clock and randomness need a
  [caller grant](HOST.md#host-effects-and-explicit-grants); source and saved
  state cannot grant access. Pending and completed effects are visible in
  state; journals refuse to replay uncertain effects.
- **Declarative machine configuration.** Pure resolve and validate, reviewed plan,
  then authorized apply.
- **Designed with agents.** CLI discovery, syntax and libraries favor clear,
  composable use. Errors are catchable values with a `kind`, message and source
  blame; some common mistakes add an advisory `hint`.

```yaml
math: !call [import, 'std:math']
prices: !call [list, 3, 5, 8]
square_price: !call [fn, [price], !call [math.square, !ref price]]
squared: !call [map, !ref square_price, !ref prices]
recovered: !call [try, !call [div, 1, 0], !call [fn, [error], !call [get, !ref error, kind]]]
```

`squared` is `[9, 25, 64]`; `recovered` is `divide_by_zero`.
([Full example](tests/cases/tutorial.yaml))

## Status

Experimental. The language, Rust API and snapshot format may change. Qualified
workloads are scoped, disposable Docker/SSH fixtures (nginx, Debian host resources
and mutually configuring peers, Ubuntu facts, a booted systemd target). The active
proving workload is the [workstation OpenSSH migration](ANSIBLE_MIGRATION.md);
production use and fleets are future work.

## Documentation

- [Language](LANGUAGE.md): syntax, evaluation, types, imports, recovery
- [Standard libraries](LIBRARY.md)
- [Host operations](HOST.md): effects, grants, command, SSH and HTTP listener lifecycle
- [North star](NORTH_STAR.md) and [charter](CHARTER.md): direction, acceptance criteria and roadmap
- [Testing](tests/README.md) and [AGENTS.md](AGENTS.md): working on Helix
