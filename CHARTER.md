# Helix Charter

The [north star](NORTH_STAR.md) governs direction and the choice of work; this
charter records its acceptance criteria, the bounds of completed work and the
continuing rules. [AGENTS.md](AGENTS.md) owns architecture and the live list of
current big tasks; [LANGUAGE.md](LANGUAGE.md), [LIBRARY.md](LIBRARY.md) and
[HOST.md](HOST.md) own implemented contracts; [tests/README.md](tests/README.md)
owns test operation and the evidence map; [CHANGELOG.md](CHANGELOG.md) and Git
own history.

**Completion rule:** check an item only when its stated scope works end to end
with automated evidence through `./manage.py`: serialized-output goldens, focused
semantic assertions and independent host observations as appropriate. A demo or
fixture alone does not qualify; tests are neither formal proofs nor adoption
evidence. A heading is complete only when nothing beneath it is open. Stated
bounds limit what completed work claims; work beyond a bound is an open item.
"Complete within bounds" is not a status.

**Admission:** open items are acceptance criteria, not automatic next tasks;
[section 12](#12-complexity-backpressure-and-consolidation) governs adding and
pursuing them. A UI is out of scope.

**Status:** sections 0–1 and 3–7 are complete; sections 2, 8 and 11 have open
items; sections 9, 10 and 12 are continuing practice; the bare-metal core is
deferred.

---

## 0–1. Foundation and core language — complete

YAML graphs, explicit source tags, lexical execution, ordinary-data round trips,
structured errors and the core language are specified in `LANGUAGE.md`.

## 2. State you can read and resume — open

If this is not great, there is no reason to use Helix over anything else.

Reversibility is a promise type. A machine that mixes it in must expose all
behavior and complete execution state (stack, heap, bindings, continuations,
iteration progress, pending effects) so it can always be serialized and restored;
hidden host state cannot carry part of the continuation. The runtime enforces
this through named, composable `promise` types and immutable `with_promise`
application; `reversible` is the registered obligation. A transition that would
lose the previous continuation is refused. Promised machines refuse ordinary host
dispatch and arbitrary effect replies. `PromisedSystem` composes promised
participants through atomic `peer_send`/`peer_receive` rendezvous in one
checkpoint; **the complete system is the restoration boundary**.

Evidence: `snapshots`, `library`, `execution`, `memory` and the
`promises`/`yaml_model` goldens. Versioned snapshots restore bounded execution in
fresh processes without source or imports, including all machine statuses and
shared bindings. Historical versions have migration fixtures; incompatible
changes require migration or documented rejection and updated fixtures.
Save/resume at every transition is compared with uninterrupted execution; a
pure region or lowered call is one transition, and stepwise checkpoints inside
one resume under the default engine.
Joint systems retain delivery receipts and participants on failed delivery;
transformation receipts bind one transition, not history. Provenance is bounded,
not a per-invocation trace. YAML boundaries and serialization contracts are
documented in `LANGUAGE.md` and `HOST.md`.

Standing decisions:

- **Edits are cosmic rays.** Externally edited state simply appeared: continue
  from it without invalidating or recomputing completed work. Retained provenance
  describes recorded execution and does not certify edited values. Structural
  snapshot validation still applies.

### Machine dependency closure and portability — complete

Distinguish captured execution state from the external environment future
effects need. Immutable storage may be shared between retained versions;
exporting a machine must materialize all reachable code, values, captures and
continuations without the original process. Snapshot validation checks encoded
structure; completeness also needs implementation review and restoration
evidence. `dependencies` implements these boundaries for saved machines:

- **Closed:** execution depends only on captured code and input data.
- **Explicitly bound:** execution additionally requires declared external
  resources; the destination supplies bindings and fresh permissions.
  Requirements carry no authority, and binding a resource reproduces neither its
  contents nor identical future observations.
- **Open:** execution can discover further dependencies, including through
  arbitrary host commands. Grants authorize operations but cannot enumerate what
  those operations use. Declarations alone do not establish closure.

Classification follows reachable capabilities and enforced boundaries, never an
author's assertion. Retained effect outcomes preserve recorded computation, not
the environment of future effects: restoration alone establishes neither
environmental reproducibility nor external rollback. Capturing an operating
environment is a separate contract.

- [x] Pure portability workload: a suspended machine finishes in another
  directory and fresh process from its checkpoint alone (`snapshots`).
- [x] Derive and enforce dependency classifications for a concrete workload before
  claiming closed or explicitly bound portability (`dependency_closure`). The
  closed import workload and a bound journaled workload (stdin, file, environment,
  file write) move and finish elsewhere; the bound one gets fresh grants there.
  The derivation is an upper bound over all embedded code, and `--effects` promises
  enforce it. Commands, SSH commands and computed operations stay open.
- [x] Expose an inspection report of captured inputs, pending external requirements
  and open boundaries (`dependencies`, `helix.dependencies.v1`). It reuses
  snapshot decoding and promise permissions. Open operations are reported, not
  enumerated, and resource contents are not captured.

### Beyond the joint restoration boundary — open

The joint `PromisedSystem` checkpoint is the only established multi-participant
restoration boundary. Independent remote restoration lies beyond it and, like
any restoration, implies neither external rollback nor exactly-once execution;
it establishes none of section 11's obligations. **Monadic composition** is the
direction for independently hosted reversible computations; it does not by
itself establish agreement about already-delivered messages.

- [ ] Admission under section 12's multi-party rule, before any work below
- [ ] Independent remote restoration: one participant restores without the rest
  - [ ] Representation and sequencing laws for monadic composition of
    independently hosted promised computations, checked by law tests
  - [ ] Delivery agreement: a restored participant and its peers agree on which
    messages were delivered; a restoration contradicting a peer's receipts is
    refused, never silently reconciled
  - [ ] Participant identity and epoch, so a stale or duplicated restored copy
    is detected before it communicates
  - [ ] For the workload, independent restoration reaches the state joint
    restoration would, or is refused

## 3. Talking to the world — complete

Caller-authorized file I/O, bounded directory listing, SQLite queries and
transactions, arguments/exit codes, environment, standard streams,
command capture, HTTP, time/randomness and JSON/YAML/CSV codecs. Pending effects
are explicit machine state; host events interrupt and resume in-memory
execution. Evidence: `effects`, `permissions`, `execution`, `semantics`,
`long_commands`, `durable_effects` and the `effects_world`/`effects_pending`/
`std_codecs` goldens.

Bounds: files and streams are UTF-8 text; HTTP is bounded requests through installed `curl`.
Retained branches need explicit host handling and share no global effect
deduplication. Caller-owned journals preserve completed effects and require
explicit reconciliation of uncertain requests; this is not exactly-once external
execution.

## 4–5. Errors and reuse

Errors are first-class data that programs can inspect and handle.

### Structured errors and recovery — complete

Structured errors are readable data with paths, spans, call chains and retained
causes. `try`, kind-matched recovery, `raise`, assertions and `finally` support
independent validation and cleanup; caught errors stay visible in saved roots.
Pure recovery checkpoints preserve completed root fields and restart unfinished
calls after correction.

File imports provide isolated namespaces, documented visibility and
circular-import diagnostics. Dependencies are repository-pinned vendored paths
(`imports`, `import_vendored`).

### Diagnostic guidance — complete

Guidance derives from authoritative syntax, scope and observed values where the
evidence supports it; an error cannot be expected to identify its cause or a fix. Diagnostic
kind and blame stay stable across entrypoints and available guidance survives
catching an error as data. The `errors` suite covers the recorded failures.

## 6. Daily tooling — complete

`run`, REPL, canonical formatter, non-executing `check`, step/trace, saved-state
inspection, content-based watch, JSON Schema/LSP and
`cargo install`; agent-first command and library discovery with `helix find`
(shell completion was removed); `std:test` supplies composable in-language
assertions, comparisons and reports used by golden checks. Evidence: `interactive`,
`inspection`, `static`, `cli`, `find`, `search`, `source_reflection`,
`pipeline`.

Bounds: plain `check` neither evaluates nor opens imports; value-dependent
failures belong to `check --evaluate`. File discovery and process supervision
remain host duties.

## 7. Trust — complete

Performance and bounded memory (`scale`, `speed`, `memory`, `resources`), differential lowering through YAML
readback (`lowering`), parser
and evaluator fuzzing (`fuzz`, `robustness`, `mutants`), a capability model for
current effects (boundaries, not OS isolation), a stability promise, language
reference, tutorial and broad-strokes changelog.

Performance limits and their counter and environment caveats are owned by
[tests/README.md](tests/README.md).

Continuing obligation: testing is a substantial engineering responsibility. New
formats, adapters and platforms extend the evidence before claiming support.
Scenario counts are not branch coverage or proofs; the Rust/Python size ratio is
a prompt to inspect gaps, not a target.

---

## 8. Types: declarative, first-class, and the machine-config niche

The long-range target is a machine config expressed as a first-class type,
resolved and checked before effects. Types share the YAML graph and evaluator;
they describe rather than coerce or act. Failures should be early and attributable,
and provenance should explain composition.

### Declarative and first-class types — complete

`LANGUAGE.md` owns the type and type-time contracts; `type_algebra`, `type_time`,
`static`, `execution`, `errors` and the `types_*` goldens supply evidence.
Types are ordinary values, and type-time evaluation is pure and bounded.
Saved type evidence may be truncated.

`helix check` analyzes a documented fragment without executing. Unresolved
obligations and exhausted budgets are explicit; a clean ordinary report does not
prove coverage or successful execution. Strict scalar checking makes a narrower,
fail-closed claim. Neither checking nor type time proves unexecuted code safe.

### Expanding the type algebra

State the meaning of each operation before choosing its syntax. Membership,
subtyping and equivalence are different questions. Every new former must compose
with existing types, reflection, diagnostics and the YAML round trip.

The implemented algebra and its bounds are specified in `LANGUAGE.md`, with
`type_algebra` and `types_*` golden evidence. Structural equality is a fourth,
separate question.

- [ ] Difference, complement and negation, only within a defined universe and a
  documented decidable fragment
- [ ] Record row constraints and explicit width/depth subtyping rules
- [ ] Refinement implication and constraint composition: which facts are
  decidable, need evidence or stay unknown
- [ ] Normalization that keeps original declarations and provenance, preserves
  denotation and terminates; confluence or uniqueness if canonical forms are promised
- [ ] For every former: documented membership, subtyping, equivalence,
  reflection, serialization and failure behavior, with positive, negative and
  boundary golden cases

### Strengthening the type system

Justified guarantees with visible assumptions. Examples and randomized checks
find counterexamples; they are not proofs. Arbitrary refinement predicates make
general implication undecidable, so a bounded checker must distinguish proved,
disproved and unknown, never treating exhausted resources as an answer.

Current evidence includes strict scalar function checks, exhaustive enumeration
of a restricted finite type fragment and replayable structural subtype derivations.
The [type core](LANGUAGE.md#type-core) is a paper specification restated as an
independent test oracle (`type_core`), not a proof. All of this is conditional on the
implemented runtime and checked rules; correspondence and mutation tests search for
defects. Formal soundness is not a goal: no workload needs a mechanized proof, and
its toolchain and proof-to-implementation correspondence would burden every semantic
change. Type evidence is strengthened against runtime behavior instead.

- [x] A small formal core (syntax, value/type domains, evaluation, typing and effect
  judgments), stating which implemented features it covers. Bound: a paper core of
  membership and subtyping over the structural fragment; refinements, shape
  constraints, function, secret, vm and promise types are excluded.
- [x] Algebraic laws for the supported fragment: subtype reflexivity/transitivity,
  equivalence, union/intersection bounds, commutativity, associativity,
  idempotence, absorption, top/bottom identities (`type_laws` within
  `type_algebra`; equivalence is defined as mutual subtyping)
- [x] Membership and subtyping algorithms sound against the core; completeness
  only for identified fragments (`type_core`: membership agrees with the core,
  `subtype` is sound for it and complete when the left side is an explicit finite type)
- [x] Decidability and resource bounds per operation; unknown or exhausted checks
  are structured results distinct from rejection and malformed declarations
  (LANGUAGE.md bounds table; `std:proof.derive` returns `proved`, `disproved`,
  `exhausted` or `unknown` and raises `type` for malformed declarations; `subtype`
  itself still answers `false` for anything not proved)
- [x] Type-time evaluation performs no run-time effects and is deterministic under
  its declared inputs; separate resource-bounded failure from termination
  (`type_time`, `finite_domains`, recorded `type_time_inputs`, VM proof-budget tests)
- [x] Merged constraints survive composition and parent order cannot change a
  successful result; defaults and override conflicts under their own rules
  (`shape_merge_identity` including generated parent permutations,
  `shape_constraint_intersection`, `shape_conflicts`). `parents` and provenance
  record declaration order.
- [x] Serialization/reflection preserve meaning, including snapshots of suspended
  execution and captured predicates (`snapshots` restores refinement and constraint
  programs mid-run; `type_core` round-trips descriptors; `type_algebra` replays
  emitted shape origins)
- [x] Reproducible algebra-law, generated-counterexample and differential checks
  through `./manage.py`, with minimized failures kept as regressions
  (`type_core`: fixed seed, greedy minimization, replayed
  `tests/fixtures/type_core/regressions.yaml`)
  - [x] Subtype laws over a generated type pool (`type_algebra`, including
    `tests/suites/type_laws.py`)

### Shapes and parent merging

An incomplete shape is an incomplete description: fields fixed, defaulted, or
demanded and left open. Merging parents composes descriptions; a concrete type has
nothing open. Shapes are small and combined freely rather than arranged in a
deep tree. The merge rules are the heart: few, written down, deterministic, and
they refuse to guess. An unresolved ambiguity is an error, never a quiet winner.

The implemented merge, membership and provenance contracts are in
[LANGUAGE.md](LANGUAGE.md#shapes-machines-and-drift), with `shape_*`,
`types_shape_*`, `shapes` and `dogfood_shape_conflict*` evidence.

- [x] A shape is a type value: everything under first-class types applies to it
  (`types_shape_first_class`; `with_field` defers to `extend`)
- [ ] The merged result emits as a plain flattened type that reads as hand-written
- [x] Every conflict of one merge is reported in one pass (`data.conflicts`;
  `shape_conflicts`, `shape_collection_overrides`)
- [ ] Conflict errors give the path and line of each disagreeing declaration
  (today: field and shape names)
- [x] An override violating a parent's field type or constraint blames the
  override and names the parent (redeclarations: `conflict` sources; values:
  `declared_by`/`supplied_by`; constraints: `added_by`; `shapes`,
  `shape_constraints`, `shape_conflicts`)
- [ ] Provenance records each field's source as a root-relative path with line,
  shows what lost and to what, records parametric instantiation arguments,
  round-trips, and does not make the resolved type harder to read or diff

### Composition over parent merging — deferred

Only pursue immutable objects, explicit message application and capability
composition when a workload demonstrates that maps and functions fall short.
Any design must specify binding, conflict resolution, polymorphic contracts,
snapshot behavior and composition laws without a parallel evaluator.

### Machine configs as type-time types

A typed desired machine description, resolved without machine contact before
observation and application. The implemented operations stay distinct: shape
realization fills defaults and validates; membership checks allowed values;
convergence compares configured values with observations and preserves unmanaged
extras. **An empty plan is not membership in a closed shape.**

Implemented: `std:machine` vocabulary (`std_machine`); pure
`drift`/`converge` over supplied data emitting canonical field-ordered `set`
steps, with extra observed fields reported in `drift.extra` and never removed
(`machine_fleet`, `convergence_policy`); the nginx shape realizes defaults and
constraints purely and rejects incomplete, invalid or effectful declarations
before observation, with `nginx.resolve` returning complete values and
`nginx.explain` adding provenance (`nginx_types`).

- [ ] A machine config is a concrete type merging parents from unfilled machine
  shapes, fully resolved at type time
  - [ ] An unfilled or conflicting field fails at type time with the shape errors above
  - [ ] No machine or network contact during resolution, enforced by the
    type-time contract rather than convention
  - [ ] Machine-only facts are typed inputs to realization, never read during
    resolution (bounded evidence: `host_facts`, section 11)
- [ ] The resolved config serializes to a complete flattened description that
  diffs well: stable order and formatting, a one-field shape change is a one-line
  change per merging parents machine, provenance separable or opt-in
- [ ] Reproducible resolution: pinned imports recorded in the resolved config,
  Helix and state-format versions recorded, byte-identical output on two machines
- [ ] Fleet-level type-time checks: a fleet is a typed collection of configs,
  constraints are ordinary predicates, a violation names every machine involved
  with paths, all violations in one pass
- [ ] Realization as an explicit step producing a plan as data from a typed
  observed state; any machine-satisfaction relation beyond convergence needs its
  own contract
- [ ] Drift in both directions as data, per field, with the type's provenance

---

## 9. Dogfooding milestones

Record actual use, friction and fallbacks; admit improvements through section
12. Adoption is measured by the selected migration (section 11), not by an
accumulation of examples.

Open adoption evidence includes real use of data transformations and diagnostics;
inspecting, editing and resuming retained state; using restricted permissions and
upgrading across snapshots; independent installation and adaptation; and reviewing
and managing real machine configuration. The longer-term bar is a week reaching
for Helix first and three recurring personal or repository workflows maintained
for a month, with fallbacks recorded.

## 10. Super dogfood

Use Helix for substantive development work both to accomplish it and to strengthen
the language through real use. Awkward composition, missing library capabilities
and runtime limits are useful feedback even when the first implementation is longer
than host code. Develop ordinary reusable functions and compose them for the tool;
do not turn its fixed workflow into a public language capability or duplicated
host policy (the golden-test migration's lesson). Success is useful responsibility
and language feedback, not code volume.

Existing dogfood responsibilities and their contracts are discoverable in
`LIBRARY.md` and the test evidence. Host code retains build bootstrap, authority,
process supervision and independent failure detection. Type checking and shape
realization stay in host code until a measured caller justifies migrating them.

Candidate migrations (formatting, static analysis, pure tooling policy) are not
obligations; each needs a concrete benefit and independent oracles. Move one complete
responsibility at a time: the Helix module becomes authoritative, production
callers use it, and the replaced host policy is removed. Preserve public contracts
and demonstrate parity, malformed-input coverage and realistic sizes. Defer a
self-interpreter or parser rewrite until lossless reflection, continuations and
bootstrap recovery make it a concrete improvement.

---

## 11. Replacing Ansible

Replacement means operating real machines reliably within a declared support
scope, not invoking shell commands from YAML. Start with Linux hosts reached
locally or over SSH; expand from demonstrated needs. Playbook syntax
compatibility and collection parity are not requirements. A scoped replacement
must state what it cannot manage.

Section 8 owns configuration resolution and pure planning; sections 2–3 own
snapshots and host effects. This section owns operational capability and
acceptance evidence.

### Qualified workloads — open

Each claim is bounded by its operator contract; none is general machine management.
All are complete except Docker nginx.

- **Docker nginx** (`docker_nginx`, `ssh_nginx`, `nginx_types`;
  [contract and qualification records](tests/fixtures/docker_nginx/README.md)).
  One pinned Debian container is managed locally or over SSH, including drift,
  failures and reconciliation. Not established: systemd or boot persistence,
  concurrent controllers, multi-file transactions, rollback or arbitrary-host
  bootstrap.
  - [ ] Requalify the migrated `std:nginx` helper framing with complete
    current-source Docker and SSH runs and update the committed qualification
    records; the existing records predate the migration, and the passing SSH
    suite and local `invalid_config` scenario are not complete requalification.
- **Typed Debian resources** (`std:linux`, `docker_linux`;
  [contract](tests/fixtures/docker_linux/README.md)). Typed resources and their
  dependencies are managed on pinned Debian, including explicit removal and SSH.
  Not established: general service support, boot persistence, templates, cron,
  firewall, concurrent-controller or fleet recovery.
- **Typed facts** (`std:facts`, `host_facts`, `docker_facts`, `docker_systemd`).
  Bounded, caller-granted collection records unknown and inaccessible states and
  consumed facts in reviews. Qualified on Ubuntu 26.10/x86_64 only; service facts
  only in the booted-systemd fixture.
- **Inventory** (`std:inventory`, `host_inventory`;
  [contract](HOST.md#host-inventory)). Typed selections and overrides retain
  provenance; connection descriptions confer no authority.
- **Provider contract and composition** (`std:provider`, `std:command`,
  `std:orchestration`; `provider_contract`, `command_provider`,
  `resource_composition`). Reviewed observe/plan/apply/verify, guarded commands,
  dependencies and handlers; callbacks are trusted and revisions author-declared.
- **SSH adapter** (`ssh_host`; [contract](HOST.md#ssh-remote-commands)).
  Caller-authorized, host-key-verified command and file transport; pre-session
  connection classifications are heuristic, as noted below.
- **Long commands, journals, locks** (`long_commands`, `durable_effects`,
  `target_coordination`). Bounded execution and cancellation, explicit uncertain
  requests, and target coordination within one cooperating lock domain.

### Open: one real host

Selected: the [workstation OpenSSH migration](ANSIBLE_MIGRATION.md), which owns
its scope, qualification status and remaining gaps; `docker_systemd` is its
[booted fixture](tests/README.md#booted-systemd-target). Which recovery and
target-coordination guarantees it needs in practice is an open question.

#### Workstation OpenSSH completion path

Follow these steps in dependency order. The migration document owns the target,
current evidence and detailed scope; update it when decisions or evidence change.
Existing fixture results count only for the conditions they actually qualify.
Real-host mutation requires a separately selected target and authorization.

- [ ] Reinspect the workstation manifest, planner and generated execution at a
  pinned revision. Record profile selection, dependency order, inspection,
  package upgrade, file ownership, effective configuration, service enablement,
  activation and failure behavior. Define the integration and single-writer
  ownership handoff, including how existing reconciliation is restored.
- [ ] Pin the supported Ubuntu release, architecture, package repository state,
  OpenSSH and systemd versions, and source revision. Make a disposable, normally
  booted systemd target representative of that scope reproducible through
  `./manage.py`, with independent observations of package version, file contents
  and metadata, effective SSH configuration, service state and connectivity.
- [ ] Implement the complete package, policy and service chain using existing
  providers and orchestration where they meet the observed source contract.
  Preserve selection and ordering, explicit authority, reviewable plans and
  operator-visible failures; handle pre-existing configuration and package and
  service decisions according to the recorded contract.
- [ ] Validate both the staged policy and combined installed configuration;
  implement and observe the source-required reload and restart behavior. Refuse
  or surface failed validation and activation, and qualify an out-of-band
  recovery route before real-host mutation.
- [ ] Qualify preview, first apply, a mutation-free second run, package/file/service
  drift and targeted repair, unmanaged-state preservation, stale review, missing
  authority, invalid configuration and activation or partial failures. Observe
  host outcomes independently and record versions and bounded evidence; retain
  existing fixture results without claiming untested conditions.
- [ ] Define target identity, local coordination and the failure model, including
  nonparticipating writers and the limits of any lock. Inject controller death
  around each package, file and service mutation; preserve uncertain requests,
  refuse blind replay, observe actual state, reconcile the exact request when
  needed, obtain fresh authority and review, and verify recovery independently.
- [ ] Integrate the chain into the workstation's normal reconciliation workflow
  against its then-current source. Preserve profile selection and failure
  reporting, transfer ownership without two active writers, and remove the
  superseded Ansible execution path for this chain while retaining the rest.
- [ ] On an explicitly authorized real target within the qualified scope, perform
  the documented migration trial with a verified out-of-band recovery route.
  Independently verify equivalent intended state and failures, a no-op rerun,
  routine change and an interrupted deployment recovered with Helix; retain a
  tested route back to workstation reconciliation.
- [ ] Record reproducible acceptance evidence, exact supported bounds and the
  migration, operation and recovery procedures. Mark the workload complete only
  when the normal workflow uses Helix, the superseded path is removed, and all
  preceding evidence and charter completion requirements hold.

#### Broader one-host capabilities

- [ ] Applying a plan: each step is an explicit effect recorded before it runs,
  resumes from the pending step, is idempotent, and leaves a fresh plan empty
- [ ] Detect supported operating systems, package managers and service managers
  before selecting adapters
- [ ] Observations carry host identity and freshness; unknown or inaccessible
  state is never treated as absence, beyond the facts schema
- [ ] SSH connection, authentication, privilege and transport failures stay
  distinguishable without parsing OpenSSH diagnostics (needs a typed protocol boundary)
- [ ] An initial resource library behind the provider contract, beyond the pinned
  Debian scope above: package managers beyond `apt` under the installer layer
  (snap and flatpak need a systemd fixture), repositories (metadata refresh, locking);
  configuration rendering (deterministic templates, validation, reviewable
  diffs); services (enabled/running, reload/restart policy, readiness);
  authorized keys; artifacts (authenticated retrieval, pins, integrity)

### Open: fleet orchestration and recovery

- [ ] Define fleet recovery, healing and regeneration before implementing them:
  what each means, which failures and environments it covers, what state and
  authority must survive, and what independent evidence establishes success.
  Regeneration's scope is deliberately undefined.
- [ ] Bounded, observable fleet scheduling: concurrency limits, serial batches,
  canaries, failure thresholds; cross-host dependencies and delegated tasks with
  unambiguous targets and authority; health-gated rolling changes; reboot,
  disconnect and reconnect with bounded readiness waits
- [ ] Stale plans and conflicting controllers beyond one cooperating lock domain
  (bound today: [target lock](HOST.md#coordinating-one-target-across-journals))
  - [ ] Admission under section 12's multi-party rule, on a disposable
    multi-controller fixture
  - [ ] A caller-authorized coordinator issues leases with monotonic fencing
    tokens; source, inventory and restored state confer none
  - [ ] The target, not only the controller, refuses mutations carrying an
    expired or superseded token
  - [ ] A partitioned controller stops before its next mutation; in-flight
    requests stay uncertain and are reconciled explicitly
  - [ ] Nonparticipating writers are detected by fresh observation and review
    matching, never assumed absent
- [ ] Declare compensations and irreversible operations explicitly
- [ ] Resume an interrupted multi-host run from one fleet-level record
  - [ ] Persist run identity, reviewed per-host plans, batch/canary position and
    journal locations; restoring supplies fresh grants and never replays uncertain effects
  - [ ] Classify every host as unstarted, applied, failed, skipped or uncertain,
    with the next action per host and for the run; never report a fleet
    successful because some hosts completed
  - [ ] Reconcile uncertain hosts independently, re-verify completed hosts by
    fresh observation, and continue only batches whose failure policy still holds
  - [ ] Detect hosts whose state or identity changed since review
  - [ ] Tolerate controller death between batches, an unreachable host on resume
    and a second controller on the same run; a lost fleet record degrades to
    per-host journals, never to silent re-application
  - [ ] Fleet status as concise text and versioned data with documented exit statuses
  - [ ] Qualify on a disposable multi-host fixture with controller kills at batch
    boundaries and mid-host

### Open: credentials, operator workflow, extensibility

Opaque caller-granted secret files already feed local/SSH command stdin and SSH
file contents, with captures suppressed before outcomes, snapshots and journals
persist (`secret_effects`, `ssh_host`). Ordinary plaintext inputs and later
secret-bearing observations are outside that boundary; opaque handles never enter
execution (`LANGUAGE.md`) and restoration needs fresh grants.

- [x] Inventory data stays separate from authority: credentials, escalation and
  provider capabilities remain caller grants (`host_inventory`: authority fields
  are schema errors; resolved SSH and local targets are refused without a
  matching grant before any process starts, and a granted connection uses only
  the grant's destination). Bound: SSH and local command effects.
- [ ] Secret-bearing ordinary data and observations, extending the opaque-input
  boundary without persisting plaintext — **deferred, low priority; do not work on
  it without a workload that needs it.** Provenance/plan/drift canaries and
  secret-manager adapters are deferred with it.
- [ ] Discoverable resolve/observe/plan/apply/verify commands with target
  selection, per-host/per-resource reports as text and versioned data, documented
  exit statuses for CI, and a supported install/upgrade path with
  controller/managed-host compatibility requirements
- [ ] A versioned provider interface with capability checks, dependency pinning,
  conformance tests for third-party providers, a published support matrix and a
  migration guide stating unsupported semantics

### Evidence required before calling it a replacement

- [ ] Infrastructure tests behind `./manage.py` for every supported
  provider/platform combination against actual host state: clean install,
  no-op, drift repair, preview accuracy, unmanaged-state preservation; injected
  authentication, permission, staleness, network and controller-death failures
  at mutation boundaries; recovery, redaction, selection and thresholds verified
  independently of Helix's own reports; realistic fleet sizes against declared budgets
- [ ] Retire Ansible for a declared real workload: the
  [OpenSSH completion path](#workstation-openssh-completion-path) is the first

---

## 12. Complexity backpressure and consolidation

Helix earns its complexity through readable programs, understandable execution
and completed real workloads. Small syntax, fewer Rust lines, more Helix code and
more checked boxes do not establish simplicity. Count the concepts a user must
learn, the interactions an implementer must preserve and the obligations an
operator must meet. Library APIs and data protocols carry these costs too.

### Admission and stopping rules

These apply continuously, including to items already listed above. Record the
reasoning in the change description and existing reference documentation; do not
create a parallel approval system or feature ledger.

- Every new public concept, builtin, evaluation rule or protocol must name a
  concrete failing workload, show the closest solution using existing
  facilities, and explain why it is insufficient. Hypothetical extensibility and
  parity with another language are insufficient reasons. A new builtin also needs
  explicit human confirmation before it is added.
- Prefer ordinary functions and explicit composition. A new runtime mechanism
  must identify the semantic or measured resource requirement existing modules
  cannot meet. Moving an implementation into Helix does not by itself simplify
  its public contract.
- Explain the added obligations: user-visible rules, affected interactions,
  diagnostics, resource costs and compatibility. State what is removed or
  consolidated, or why a net increase is necessary. Do not force unrelated
  removals to satisfy a feature-count quota.
- Evaluation changes must account for lexical scope, laziness, memoization,
  error handling, effects, stepping and retained machines, with focused
  regressions through `./manage.py`; no second evaluator and no exhaustive
  combinatorial test project.
- When supporting machinery expands beyond the chosen workload, narrow or defer
  the feature. Correctness, security and diagnostic repairs remain necessary; a
  repair that introduces new semantics needs the same justification.
- Simplification must preserve required behavior or explicitly migrate it.
  Independent evidence includes process/state observations and harness fault
  injection; it does not require the host to recompute each Helix assertion or
  duplicate its decision policy. Test the boundary independently. Do not weaken
  failure detection, suppress diagnostics or omit limitations.
- Finish one defining workload before broadening. Replacing the active target
  requires recording why it failed to provide evidence and what is deferred.
  Completion does not authorize the rest of the roadmap: review which mechanisms
  the workload used, which complicated it and which remain speculative.
- Each consolidation shows the same workload before and after, the rules or
  competing paths removed, and the relevant acceptance checks. Line and builtin
  counts are supporting observations, never success criteria.
- **Multi-party rule.** Guarantees spanning participants, controllers or hosts
  (independent restoration, fencing, fleet recovery) are admitted only after
  naming the workload and the guarantees it needs and stating the failure model:
  crash points; partitions; duplicated, delayed or reordered messages; stale
  controllers; nonparticipating writers. Unmodeled failures are outside the
  contract and documented as such. Qualify on a disposable fixture behind
  `./manage.py` that injects each modeled failure at every commit and dispatch
  boundary and observes outcomes independently of Helix's own reports.

---

## Bare-metal core — deferred

Deferred until an embedded workload exists. The direction is a compiled
bare-metal target for programs developed unlowered. It must match unlowered
results, error values and budget outcomes exactly, with no stepwise fallback to
own failures; trace fidelity is optional. It shares the lowered tier's single IR
and is gated by differential tests. Prerequisites: a core-owned YAML value with an
optional hosted parser frontend, removal of hosted snapshot and runtime
dependencies, and continued `./manage.py build --core` coverage.

## Settled decisions

Decided in [LANGUAGE.md](LANGUAGE.md): actor declarations, explicit effect
yield, opt-in annotations, type-time regions, structural shape membership and
merge rules. Executable persistence uses versioned snapshots; inspection and
pure failed-run recovery are separate, non-restorable formats. Membership,
realization, subtyping and convergence stay distinct (section 8), as do provider
lifecycle and orchestration (from the nginx consolidation).
