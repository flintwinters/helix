# Helix

Think like a mathematician. Helix makes execution as readable as source:
programs, values and immutable machines are YAML graphs. Errors are first-class
data; do not assume they can explain their cause or prescribe a fix. Agents are
the primary users, so prefer designs they get right first try, supported by
recorded behavior.

All new builtins require human confirmation. Building Helix must not require
running Helix; APIs and CLI tooling are in scope, a UI is not. Dogfood real
development work with ordinary reusable Helix functions. Keep one implementation
of each responsibility; tests use independent observation and fault injection.

The [north star](NORTH_STAR.md) and [charter admission rules](CHARTER.md#12-complexity-backpressure-and-consolidation)
gate development. State how work advances the defining workflow or its
trustworthy operation. Correctness, security and diagnostic repairs remain in
scope; the proving ground is a qualified real playbook migration.

## Architecture and entrypoints

- [LANGUAGE.md](LANGUAGE.md) owns syntax and execution semantics, including
  YAML readback requirements for lowered representations. Write source with
  `!call`, `!ref` and `!literal` tags. [src/model.rs](src/model.rs),
  [src/graph.rs](src/graph.rs) and [src/eval.rs](src/eval.rs) implement the model
  and evaluator.
- [src/vm.rs](src/vm.rs), [src/snapshot.rs](src/snapshot.rs) and
  [src/vm/peers.rs](src/vm/peers.rs) own execution, restoration and coordinated
  peers. [HOST.md](HOST.md) owns effects, caller grants and recovery boundaries;
  host effects are supplied by registered `EffectLibrary` values.
- [LIBRARY.md](LIBRARY.md) owns standard library contracts. Qualification is
  limited to the environments described in [tests/README.md](tests/README.md).
- [manage.py](manage.py) is the tooling and testing entrypoint. Discover commands
  with `./manage.py --help` and suites with `./manage.py test --describe`.
  [tests/README.md](tests/README.md) owns test operation and evidence. Use the
  wrappers for runtime usage logging; Helix `std:test` owns test comparisons.
- [src/graph/reflect.rs](src/graph/reflect.rs) owns source reflection and the
  static checker beneath the evaluator; [src/tooling/](src/tooling/) owns the
  source tools and discovery built on them. Reuse the parser and scoping rules,
  report undecidable results as unknown and keep provenance bounded. Tool
  reports are agent-first and versioned. The module graph is acyclic
  (`./manage.py quality lint`): import items from their owning module.
- Default Cargo features provide HTTP, SQLite and regex drivers; HTTP and SQLite
  also gate their standard modules. `./manage.py build --core` must pass without
  them, and omitted libraries must fail explicitly with rebuild guidance.

## Current big tasks

1. Advance the [workstation OpenSSH migration](ANSIBLE_MIGRATION.md), its
   integration and independent recovery evidence. Expand providers only for
   demonstrated workload needs.
2. Extend reversible and distributed execution only for concrete workloads;
   the charter records the boundaries beyond coordinated restoration.
3. Preserve the explicit YAML model and bounded source evidence; strengthen type
   evidence against runtime behavior without claiming formal soundness.
4. Bare-metal core is deferred until an embedded workload exists. It requires a
   core-owned YAML value with an optional hosted parser frontend, removal of
   hosted snapshot and runtime dependencies, and continued core-build coverage.
   The deployment direction is a compiled bare-metal target of programs developed
   unlowered. It must match unlowered results, error values and budget outcomes
   exactly, with no stepwise fallback to own failures; trace fidelity is optional.
   It shares the lowered tier's single IR and is gated by differential tests.
