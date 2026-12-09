# Helix

Think like a mathematician would.

## Motivation

All new builtins require confirmation from a human before adding.

Make execution as readable and explicit as source. Helix is an experimental Rust
runtime in which programs, values and running machines are immutable YAML graphs.
Stepping one machine never changes a retained copy. Ordinary data round-trips
through YAML; inspection output is read-only, not restorable. Editing source or
saved state neither invalidates completed work nor certifies the edited values.

Errors are first-class data and the main way users and agents learn Helix: every
failure should say what was rejected, where, and how to fix it.

**Development gate:** No development proceeds unless it can be justifiably shown
to further the [north star](NORTH_STAR.md) directionally. State the connection to
the defining workflow or its trustworthy operation when deciding what to work on;
apply the north star's decision filter and the admission rules in
[CHARTER.md](CHARTER.md) section 12. Correctness, security and diagnostic repairs
remain part of trustworthy operation. The proving ground is a qualified real
playbook migration.

Building Helix must not require running Helix. Expose APIs and CLI tooling; a UI
is out of scope.

Dogfood real development work in Helix, both to get it done and to improve Helix
from the feedback. Dogfood need not be shorter than host code. Compose ordinary
reusable functions rather than publishing a workload's fixed harness as an API.
Keep one implementation of each responsibility: tests detect failures through
independent observation and fault injection, not by re-implementing the same
decisions in another language.

Agents are the primary users: prefer the design a model gets right first try,
judged by recorded agent behavior.

## Architecture and authoritative entrypoints

- [LANGUAGE.md](LANGUAGE.md) owns syntax and execution semantics. Write source only with
  `!call`/`!ref`/`!literal` tags; `{"!call": ...}` maps are only the normalized form
  (JSON, error paths, inspection; `$call`-style keys are accepted aliases), and the static suite rejects them in written YAML.
  [src/model.rs](src/model.rs), [src/graph.rs](src/graph.rs) and
  [src/eval.rs](src/eval.rs) lead into the immutable model and iterative evaluator.
- Speed work must keep the YAML nature. Any lowered representation `L` needs a readback
  `read: L -> YAML` that is injective on reachable states, round-trips (`read(lower(y)) = y`,
  losing no source structure, names, order or spans) and commutes with execution
  (`read(step_L(s)) = step_YAML(read(s))`). Lowered form may be the real machine state,
  but YAML export must work wherever the machine is observable. Prove it with
  differential tests through `read`.
- [src/vm.rs](src/vm.rs) owns public machine execution;
  [src/snapshot.rs](src/snapshot.rs) owns versioned machine restoration, while
  [src/vm/peers.rs](src/vm/peers.rs) owns the coordinated-system envelope (charter section 2).
- [HOST.md](HOST.md) owns capabilities, effects, command/SSH lifecycle and durable
  recovery. Authority comes from the caller's grants, never from source or saved state.
  Journals refuse to replay uncertain effects; process cleanup is not remote fencing,
  rollback or exactly-once execution.
- [LIBRARY.md](LIBRARY.md) owns standard library contracts. Declarative application
  composes types, inventory, orchestration and providers on the ordinary evaluator.
  A workload is qualified only for the fixture environment
  [tests/README.md](tests/README.md) describes, not for general fleets or services.
  The supported platform is Debian only (APT-managed); other distributions are unsupported.
- [manage.py](manage.py) is the single tooling and testing entrypoint
  (`./manage.py --help`, `./manage.py test --describe`); [tests/README.md](tests/README.md)
  owns test operation and evidence. Use its wrappers so runtime invocations reach the
  usage log. Test comparisons are written in Helix with `std:test`; Python captures
  observations, supervises replay and writes expectations only on explicit `--bless`.
  Goldens pin serialized output; semantic tests assert focused values.
- [src/tooling/](src/tooling/) leads into checking, reflection, search and editor
  tooling. Reuse the authoritative parser and scoping rules. Static analysis never
  executes and reports what it cannot decide as unknown. Provenance stays bounded.

- Host effects are served by registered `EffectLibrary` values (`Libraries::default()` is the
  standard set; `Libraries::none()` refuses everything), not a fixed operation match.
- Core versus hosted libraries: Cargo features `http`, `sqlite`, `regex` (all default) gate the
  third-party-backed drivers and, for `http`
  and `sqlite`, their `std:` modules (absent, so imports fail statically); `./manage.py build --core` must keep passing without them, and an
  omitted library fails with a rebuild instruction, never silently. Core still depends on
  `yaml-rust2` (the `Yaml` value is pervasive), `serde_json` and `libc`, and on `std`.

Follow these entrypoints instead of duplicating inventories or procedures here. Keep
the [README](README.md) concise. Tool output is agent-first: scoped, actionable,
progressively discoverable, with complete versioned YAML reports.

## Current big tasks

1. Advance the selected [workstation OpenSSH migration](MIGRATION.md), including its
   integration, supported scope and independent recovery evidence. Expand providers
   only for demonstrated needs of that workload.
2. For a concrete workload, derive, enforce and inspect which dependencies are closed,
   explicitly bound or open (charter section 2). Shared immutable storage alone does
   not make an environment closed.
3. Extend reversible/distributed execution only for concrete workloads. Coordinated
   peers restore together; independent remote restoration, same-target fencing, fleet
   recovery and secret-bearing data stay open in the charter's "Beyond the joint
   restoration boundary" checklist.
4. Keep the explicit YAML model and bounded source evidence as syntax and tooling
   evolve; provenance must not grow into unbounded execution history.
5. Deferred by decision: bare-metal core. It needs `yaml-rust2`'s `Yaml` replaced by a core-owned
   type (parse events through a frontend trait; keep `yaml-rust2` as an optional hosted
   frontend, no home-grown parser), `serde_json` out of snapshots, `no_std` shims for
   `HashMap`/`OnceLock`/`Mutex`/`thread_local`, and a `posix` feature. Resume only when an
   embedded workload exists; each step must keep `./manage.py build --core` green.
6. Strengthen bounded type evidence against runtime behavior; formal soundness
   remains open (charter section 8).
