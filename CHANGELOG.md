# Changelog

Major capability changes in the experimental 0.1 development line. These are
milestones, not stable releases; compatibility boundaries live in
[LANGUAGE.md](LANGUAGE.md). Detailed implementation history remains in Git.

## Current development

- `std:linux` files accept a `validate` argv run on the staged candidate (an
  argument exactly `%s` is replaced by its path) before it replaces the live
  file; a nonzero exit fails the resource and leaves the live file unchanged,
  and resolution refuses a validator without `%s`. The OpenSSH workload checks
  its fragment with `sshd -t` on the booted-systemd fixture.

- `std:proof.derive` distinguishes `proved`, `disproved` (with a checked
  witness), `exhausted` (finite domain over 1024 values) and `unknown`, and
  proves predicate-free finite types by enumeration. Malformed declarations
  now raise `type` instead of returning `unknown`. LANGUAGE.md states the type
  core and per-operation bounds; the `type_core` suite checks the
  implementation against it.

- `dependencies FILE` reports a snapshot's or journal's dependency class
  (`helix.dependencies.v1`: `closed`, `bound` or `open`), the operations it can
  still request with example sites, the pending request and captured effects.
  `snapshot --effects OPS` and `perform --effects OPS` attach a promise that
  permits only those operations, so the class is `enforced` rather than only
  derived.

- Renamed the object-oriented type vocabulary to functional terms (breaking):
  builtin `class` is `shape`, `inherit` is `from_parents`, `mixin` is
  `with_promise`, the descriptor `type: class` is `type: shape`, and the
  `abstract` error kind is `unfilled`. Snapshots that hold the old names are
  refused as unknown; sources must be rewritten.

- Removed builtins `each`, `equivalent`, `parents` and `text_starts_with`: use
  `map`, `subtype` in both directions, `!call [get, shape, parents]` and `slice`
  with `eq`. `text_join`, `text_repeat` and `csv_dump` moved into `std:text.join`,
  `std:text.repeat` and `std:csv.dump`, written in Helix; `std:text.replace` is now
  `join(split(...))`, so it no longer needs the `regex` feature and its `from`
  follows `split`'s 1–1024 character rule. Snapshots holding an `each`
  continuation are refused as an unknown actor.

- Executable snapshots are version 5: version 3 adds error hints, version 4 drops
  slash-joined error `path` strings and version 5 shares lazy data bindings within
  their activation. Versions 1–4 migrate on restore and are pinned by checkpoints
  from the historical runtimes; a document using fields or continuations newer
  than its version is refused. Restoration still requires the matching runtime.

- `std:transform` checks relational contracts (preconditions, postconditions and a
  mandatory frame) and reports accepted, rejected or unknown obligations.
  `propose` binds a review to the contract, base, arguments and candidate; `apply`
  rechecks it under the current contract (rejecting a malformed one before any
  callback runs) and returns a round-trippable receipt. `strengthen` adds a
  promise to a retained machine through `with_promise` admission. Receipts are not
  signatures and grant no host authority.

- `std:proof` derives and independently verifies bounded structural subtype
  certificates; unsupported relationships stay `unknown`. `std:test` adds
  `finite_values` and `product` for exhaustive checks over finite domains under
  `type_time`.

- `check --strict [--function NAME]` fails closed over a restricted scalar fragment:
  an annotated function and its reachable local scalar functions and constants
  are checked statically, and unsupported expressions or unresolved obligations
  fail rather than stay `unchecked`. It does not establish termination.

- Plain `check` links imports as `run` does, checks builtin calls against their
  prototypes (refining results of `concat`, `fold` and other polymorphic builtins
  from their operands), and `check --complete` fails while any obligation stays
  `unchecked` or `exhausted`.

- Promised machines compose reversible bounds and effect restrictions; coordinated
  peers checkpoint and restore jointly, and tampered delivery receipts are refused.
  Independent remote restoration and fencing remain open.

- `run` prints compact results by default; `--details` restores the object graph.
  Discovery is agent-first: one command table, hierarchical help and library
  browsing, and `helix find` over typed builtin signatures. Shell completion was
  removed. The `duplicates` builtin became the ordinary `std:list.duplicates`.

- Dotted self-references report cycle errors instead of exhausting work. Host
  effects add a bounded `dir_list` and atomic SQLite `transaction`; text adds
  `regex_replace`, `std:text.replace` and `std:text.matches`.

- Errors carry an optional advisory `hint` derived from the builtin registry,
  lexical scope, standard-module exports and reached map members: builtins used as
  values, unimported std exports, misspelled names and members, module maps used as
  call actors and unsupported tags such as `!if`. Messages name the rejected tag or
  actor. Type failures now show a bounded excerpt of the rejected value and name the builtin
  argument or form operand; arity failures name the parameters; `get` names the
  missing key or list length; YAML parse failures hint at their structural cause;
  LSP diagnostics and `try`-caught values carry the hint.

- `std:linux` packages form an installer layer keyed by manager: configuration nests
  `packages: {apt: {...}}` and ids are `package:MANAGER:NAME`. `apt` is the only
  defined and Docker-qualified manager; others need their own workload and fixture.

- Caller-owned durable effect journals preserve completed outcomes, refuse blind
  replay after controller death, and support explicit reconciliation of the exact
  uncertain request. Restoration requires fresh grants; target locking, rollback
  and secret-safe persistence remain separate obligations.

- Versioned executable snapshots preserve complete bounded continuations, captures,
  linked source graphs and pending effects across processes. Explicit snapshot and
  restore commands support live-local edits and reject unsupported versions;
  inspection and pure source recovery keep their existing separate formats.

- Declarative types now validate nested defaults before membership and report
  expected values, actual values, missing-field presence and predicate failures
  with source blame. Direct function arguments retain their own locations.
  Successful annotations leave bounded inspection evidence; live captures are
  summarized and truncation is explicit.
- Non-executing checks cover a bounded annotation and expression fragment,
  including unused function bodies and ordinary type descriptors. Unsupported
  reasoning stays explicitly unchecked. Runtime contracts remain authoritative.
- Caller-granted SSH commands add strict host-key verification, noninteractive
  authentication and explicit escalation grants. Loopback acceptance covers the
  documented subset; general remote provisioning remains open. Durable journals
  supply a separate effect-boundary recovery contract.

## Configuration and development workflows

- Typed inventory, resource providers, guarded commands and dependency/handler
  orchestration support explicit observation, review, application and verification.
  A disposable Docker nginx workload demonstrates local convergence, no-op
  reapplication, drift repair and fresh reconciliation after failures. The same
  policy is qualified over caller-granted SSH, including explicit uncertainty
  reconciliation and fresh-process continuation after controller death. This
  covers one pinned Debian container/root/helper combination, not a general
  remote platform or a completed Ansible migration.
- An opt-in Ubuntu 26.10 target boots systemd as PID 1 in an unprivileged
  container, and `std:facts` service facts are checked there against `systemctl`
  locally and over SSH. `std:linux` also manages `services` (`active`, `enabled`), and the
  OpenSSH package, password-login file and `ssh.service` chain is applied and
  drift-repaired there with independent observers; failure recovery remains open.
- Immutable linked file modules are usable in pure type-time regions. Purity and
  source-loading authority remain separate; reproducibility depends on the whole
  linked source graph and recorded inputs.
- Production testing uses Helix policy for selection, reports, golden decisions
  and robustness mutation plans. Python retains independent bootstrap, process
  supervision and validation of policy claims. SQLite effects support usage logging.
- The redundant `closure` form was retired in favor of ordinary `let` and `fn`.
  Core semantics, library APIs and host operations now have separate manuals.

## Runtime foundation

- Explicit YAML calls, lexical references and literals define a pure expression
  language with immutable collections, first-class closures and retained machines.
  Structured errors retain source locations, call chains and causes.
- Type descriptors, refinements, annotations, shape composition and pure type-time
  evaluation support configuration planning as ordinary values and functions.
- Caller-authorized effects provide file/stream access, local commands, HTTP,
  environment, time and randomness. Pending effects and interruption preserve
  in-memory continuations; saved inspection graphs are not executable snapshots.
- Imports, pure error recovery, stepping, inspection, REPL, formatting, watch
  and LSP support daily development through `manage.py`.
