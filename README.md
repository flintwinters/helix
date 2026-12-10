# Helix

Helix is an experimental runtime, written in Rust, in which programs, running
machines and errors are YAML documents. The aim is a tool for configuring
machines whose work you can review before it runs and pick up again after it
fails.

## The ideas

Source is YAML with three explicit tags: `!call` invokes something, `!ref`
reads a name, and `!literal` marks data that must not be evaluated. Every other
scalar is a literal string or number, so quoting and key order carry no meaning.

```yaml
math: !call [import, 'std:math']
prices: !call [list, 3, 5, 8]
square_price: !call [fn, [price], !call [math.square, !ref price]]
squared: !call [map, !ref square_price, !ref prices]
recovered: !call [try, !call [div, 1, 0], !call [fn, [error], !call [get, !ref error, kind]]]
```

This evaluates `squared` to `[9, 25, 64]` and `recovered` to `divide_by_zero`
(see the [full example](tests/cases/tutorial.yaml)).

A running program is an immutable value. Stepping a machine returns a new
machine and leaves the old one unchanged, so you can keep earlier versions and
advance them independently. Versioned snapshots save and restore a machine in
the middle of a run. The read-only output of `inspect` is meant for people and
cannot be restored.

An error is a map with a `kind`, a message, a source position and the path
into the YAML where it occurred. Programs can catch errors with `try`. Common
mistakes, such as a misspelled name or swapped arguments, also get a `hint`;
most other errors do not.

Programs cannot touch files, processes, the network, the clock or randomness
unless the caller grants access. Saved state cannot grant access either. A
pending or completed effect appears in the machine's state. After an
interruption, Helix will not replay an effect whose outcome is unknown.

Machine configuration has three steps. Helix resolves and validates the
desired state without side effects, produces a plan for review, and applies
that plan only when the caller has granted the needed access.

## Status

Helix is experimental, and the language, the Rust API and the snapshot format
may change. It has been tested only against disposable Docker and SSH setups:
nginx, Debian host resources, peers that configure each other, and Ubuntu
facts. It is not ready for production or for managing real fleets.

## Documentation

- [Language](LANGUAGE.md): syntax, evaluation, types, imports and recovery
- [Standard libraries](LIBRARY.md)
- [Host operations](HOST.md): effects, grants, commands, SSH and HTTP
- [Charter](CHARTER.md): design principles and roadmap
- [Testing](tests/README.md) and [AGENTS.md](AGENTS.md): working on Helix
