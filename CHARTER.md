# Helix Charter Cockpit

The [north star](NORTH_STAR.md) governs development direction and the choice of
work; this charter supplies its acceptance criteria and continuing rules.

This charter records direction, open acceptance criteria and the bounds of completed work.
[AGENTS.md](AGENTS.md) owns project architecture and current priorities;
[LANGUAGE.md](LANGUAGE.md), [LIBRARY.md](LIBRARY.md) and [HOST.md](HOST.md)
own implemented contracts. [tests/README.md](tests/README.md) owns test operation
and the evidence map; [CHANGELOG.md](CHANGELOG.md) and Git history own how
completed work got there.

**Completion rule:** check an item only when its stated scope works end to end
and has automated evidence through `./manage.py`. Language features need regression
coverage of their observable contracts: use goldens in `tests/cases/` for exact
serialized output and focused assertions for semantic values. Host behavior needs
independent host observations.
A demo or a `tests/programs/` fixture alone does not qualify. Parents stay open
while any stated obligation remains open. Tests do not establish formal proofs
or real-world adoption; those milestones need their own evidence.

**Compaction rule:** a completed element shrinks to its contract, its bounds and
the names of its evidence (suites and golden cases, discoverable with
`./manage.py test --describe`). Stated limits are never compacted away: what a
completed element does *not* establish stays written here.

**Direction:** follow the north star through first-class types, pure
resolution and validation, and caller-authorized effects.

**Status:** sections 0–7 are complete within their stated runtime bounds.
Qualified workloads and their limits are in section 11. Type evidence remains
bounded (section 8). This does not establish general machine application, a real
playbook migration, secret-safe arbitrary data, remote fencing, fleet recovery,
independently distributed reversibility, formal type-system proofs or adoption.

**Current focus:** the "Current big tasks" in [AGENTS.md](AGENTS.md) are the live
list. First-class errors and recovery are part of the execution model (sections
4–5).

Open items throughout this charter are acceptance criteria or possibilities,
not automatic next tasks; the current focus and section 12 govern admission.
Building a UI is out of scope; execution remains accessible through APIs and
CLI tooling.

**Admission rule:** section 12 governs every addition and policy migration.
Complete useful workloads and simplify existing semantics before opening another
feature family. Completed audits do not retire these continuing rules.

---

## 0–1. Foundation and core language — complete

YAML representation graphs retain parent links, source spans and root-relative
paths. Explicit `!call`/`!ref` tags use lexical lookup; `!literal` protects arbitrary data. Scalar style and mapping
order do not affect execution; cycles are detected and diagnostics are
structured. Finished ordinary-data roots round-trip through YAML.

Values, checked operators, lazy control forms, bounded iteration, YAML function
declarations, lexical closures and recursion with a clean depth-limit error are
specified in `LANGUAGE.md`, without silent coercion.

## 2. State you can read and resume — complete within bounded runtime contracts

If this is not great, there is no reason to use Helix over anything else.

Reversibility is a promise type. A machine that mixes it in must expose all
behavior and complete execution state (stack, heap, bindings, continuations,
iteration progress, pending effects) so it can always be serialized and restored;
hidden host state cannot carry part of the continuation. The runtime enforces
this through named, composable `promise` types and immutable `mixin`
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
Save/resume at every transition is compared with uninterrupted execution.
Joint systems retain delivery receipts and participants on failed delivery;
transformation receipts bind one transition, not history. Provenance is bounded,
not a per-invocation trace. YAML boundaries and serialization contracts are
documented in `LANGUAGE.md` and `HOST.md`.

Standing decisions:

- **Edits are cosmic rays.** Externally edited state simply appeared: continue
  from it without invalidating or recomputing completed work. Retained provenance
  describes recorded execution and does not certify edited values. Structural
  snapshot validation still applies.
- **Monadic composition** is the direction for independently hosted reversible
  computations. Representation, sequencing laws and transport/restoration
  protocol need a workload and evidence. It does not by itself establish
  agreement about already-delivered messages; the joint boundary stays in force.

Not established: external rollback, secret-safe serialization, distributed
rollback, remote fencing, independently restored remote participants (see
[beyond the joint restoration boundary](#beyond-the-joint-restoration-boundary--open)).

### Machine dependency closure and portability — open

Distinguish captured execution state from the external environment future
effects need. Immutable storage may be shared between retained versions;
exporting a machine must materialize all reachable code, values, captures and
continuations without the original process. Snapshot validation checks encoded
structure; completeness also needs implementation review and restoration
evidence. The boundaries below are design direction, not implemented
classifications:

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
- [ ] Derive and enforce dependency classifications for a concrete workload before
  claiming closed or explicitly bound portability.
- [ ] Expose an inspection report of captured inputs, pending external requirements
  and open boundaries, reusing snapshot and capability representations instead of
  an independent dependency inventory. Incomplete knowledge stays explicit,
  including dependencies discovered only by future commands.

### Beyond the joint restoration boundary — open

The joint `PromisedSystem` checkpoint is the only established multi-participant
restoration boundary. Four obligations lie beyond it. They are independent:
evidence for one establishes none of the others, and none implies external
rollback or exactly-once execution. Open an obligation only for a concrete
workload that needs it (section 12); the others stay deferred.

- [ ] Admission, required before work on any obligation below
  - [ ] Name the workload, the obligations it needs and those it leaves deferred
  - [ ] State the failure model: crash points, partitions, duplicated, delayed or
    reordered messages, stale controllers and nonparticipating writers.
    Unmodeled failures are outside the contract and documented as such.
  - [ ] Qualify on a disposable multi-participant fixture behind `./manage.py`,
    injecting each modeled failure at every commit and dispatch boundary and
    observing outcomes independently of Helix's own reports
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
- [ ] Remote fencing beyond one cooperating lock domain (bound today:
  [target lock](HOST.md#coordinating-one-target-across-journals))
  - [ ] A caller-authorized coordinator issues leases with monotonic fencing
    tokens; source, inventory and restored state confer none
  - [ ] The target, not only the controller, refuses mutations carrying an
    expired or superseded token
  - [ ] A partitioned controller stops before its next mutation; in-flight
    requests stay uncertain and are reconciled explicitly
  - [ ] Nonparticipating writers are detected by fresh observation and review
    matching, never assumed absent
- [ ] Fleet recovery: section 11's fleet orchestration and recovery list. It
  composes per-host journals and target coordination; a fleet record never
  replaces them.
- [ ] Secret-bearing ordinary data — **deferred, low priority; do not work on it
  without a workload that needs it.** Bound today: opaque caller-granted handles
  never enter execution (rule in `LANGUAGE.md`); restoration needs fresh grants and
  canary checks cover the command/SSH channels (`secret_effects`, `ssh_host`).
  Not established: secret-safe arbitrary data, provenance/plan/drift canaries,
  secret-manager adapters.

## 3. Talking to the world — complete within supported adapter bounds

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
execution. Distributed recovery and effectful reversibility beyond section 2's
bounded promise remain open.

## 4–5. Errors and reuse

Errors are first-class data that programs can inspect and handle. An error cannot
be expected to explain its cause or prescribe a correction. Diagnostic repairs
are always admissible (section 12); a new diagnostic field or command still
justifies itself with an observed failure.

### Structured errors and recovery — complete

Structured errors are readable data with paths, spans, call chains and retained
causes. `try`, kind-matched recovery, `raise`, assertions and `finally` support
independent validation and cleanup; caught errors stay visible in saved roots.
Pure recovery checkpoints preserve completed root fields and restart unfinished
calls after correction; executable restoration is section 2's separate format.

File imports provide isolated namespaces, documented visibility and
circular-import diagnostics. Dependencies are repository-pinned vendored paths
(`imports`, `import_vendored`).

### Diagnostic guidance — complete for the recorded failure review

Where supported by the available evidence, name the rejected syntax, binding,
operand or declaration and offer a correction. Derive guidance from authoritative
syntax, registries, lexical scope and observed values; do not assume every error
can identify its cause or a fix. Keep diagnostic kind and blame stable across
entrypoints, and preserve available guidance when an error is caught as data.

The review used recorded usage failures. The errors suite covers
builtin actors used as values, unsupported tags, module calls, value cycles,
unknown types, unbound recursive type variables and the two recorded malformed
flow sequences. These regressions measure diagnostic behavior.

## 6. Daily tooling — complete within current CLI/editor scope

`run`, REPL, canonical formatter, non-executing `check`, step/trace, saved-state
inspection, content-based watch, JSON Schema/LSP and
`cargo install`; agent-first command and library discovery with `helix find`
(shell completion was removed); `std:test` supplies composable in-language
assertions, comparisons and reports used by golden checks. Evidence: `interactive`,
`inspection`, `static`, `cli`, `find`, `search`, `source_reflection`,
`pipeline`, `workbook`, `editor`.

Bounds: plain `check` neither evaluates nor opens imports; value-dependent
failures belong to `check --evaluate`. Inspection reads saved states and
inspection snapshots, not restorable continuations. File discovery and process
supervision remain host duties.

## 7. Trust — complete within current runtime bounds

Performance and bounded memory (`scale`, `speed`, `memory`, `resources`), differential lowering through YAML
readback (`lowering`), parser
and evaluator fuzzing (`fuzz`, `robustness`, `mutants`), a capability model for
current effects (boundaries, not OS isolation), a stability promise, language
reference, tutorial and broad-strokes changelog.

The `speed` suite uses instruction counts when available and enforces compatible
pinned limits where applicable; its wall-time history is informational. `scale`
also enforces execution-time bounds. See the test evidence for counter and
environment limitations.

Continuing obligations:

- Testing is a substantial engineering responsibility. New formats, adapters and
  platforms extend the evidence before claiming support. Every suite is
  reproducible through `./manage.py`. Scenario counts are not branch coverage or
  proofs; the Rust/Python size ratio is a prompt to inspect gaps, not a target.
- Persistence: a snapshot format change extends the committed compatibility
  fixtures and the save/resume-at-every-transition comparison.

---

## 8. Types: declarative, first-class, and the machine-config niche

The long-range target. A type is ordinary readable YAML, a value like any other,
and a machine config is a type rather than a script: everything about it is
known and checked at type time, before any effect touches a machine.

Principles that settle most design questions in this section:

- **One language, one graph.** Types live in the same object graph, YAML and
  evaluator as programs and state. No schema dialect, template layer or generics
  syntax. If a feature needs a second notation, the design is wrong.
- **Readable types, explicit persistence boundaries.** Ordinary type data can be
  read, diffed, edited and re-read. Predicates keep executable captures only
  through versioned snapshots; inspection graphs are not executable source.
- **A type describes, it does not act.** It never converts, coerces, fetches or
  repairs; checking passes or yields error data.
- **Wrong is loud and early.** Move failures from "halfway through changing a
  machine" to "before anything ran", all at once, each blamed on a node.
- **Explain where things came from.** "Who set it and why did it win" is answered
  from the state, not from a debugger or a precedence table in the reader's head.

```yaml
has_ssh: !call [class, {ssh_port: {type: port, default: 22}}]
server: !call [class, {hostname: string, packages: !call [list_of, !ref string]}]
web01: !call [inherit, !call [server, !ref has_ssh], {hostname: web01, packages: [nginx]}]
```

### Declarative and first-class types — complete within documented bounds

`LANGUAGE.md` owns the type and type-time contracts; `type_algebra`, `type_time`,
`static`, `execution`, `errors` and the `types_*` goldens supply evidence.
Types are ordinary values, and type-time evaluation is pure and bounded.
Inspection is not executable restoration, and saved evidence may be truncated.

`helix check` analyzes a documented fragment without executing. Unresolved
obligations and exhausted budgets are explicit; a clean ordinary report does not
prove coverage or successful execution. Strict scalar checking makes a narrower,
fail-closed claim. Neither checking nor type time proves unexecuted code safe.

### Expanding the type algebra

State the meaning of each operation before choosing its syntax. Membership,
subtyping and equivalence are different questions. Every new former must compose
with existing types, reflection, diagnostics and the YAML round trip.

The implemented algebra and its bounds are specified in `LANGUAGE.md`, with
`type_algebra` and `types_*` golden evidence. Membership, subtyping, equivalence
and structural equality remain distinct.

- [ ] Difference, complement and negation, only within a defined universe and a
  documented decidable fragment
- [ ] Record row constraints and explicit width/depth subtyping rules
- [ ] Refinement implication and constraint composition: which facts are
  decidable, need evidence or stay unknown
- [ ] Normalization that keeps original declarations and provenance; state when
  it is canonical and meaning-preserving
- [ ] For every former: documented membership, subtyping, equivalence,
  reflection, serialization and failure behavior, with positive, negative and
  boundary golden cases

### Strengthening and proving the type system

Justified guarantees with visible assumptions. Examples and randomized checks
find counterexamples; they are not proofs. Arbitrary refinement predicates make
general implication undecidable, so a bounded checker must distinguish proved,
disproved and unknown, never treating exhausted resources as an answer.

Current evidence includes strict scalar function checks, exhaustive enumeration
of a restricted finite type fragment and replayable structural subtype derivations.
These are conditional on the implemented runtime and checked rules; correspondence
and mutation tests search for defects. They do not discharge the formal core,
soundness or mechanization obligations below.

- [ ] A small formal core (syntax, value/type domains, evaluation, typing and
  effect judgments), stating which implemented features it covers
- [ ] Algebraic laws for the supported fragment: subtype reflexivity/transitivity,
  equivalence, union/intersection bounds, commutativity, associativity,
  idempotence, absorption, top/bottom identities
- [ ] Membership and subtyping algorithms sound against the core; completeness
  only for identified fragments
- [ ] Decidability and resource bounds per operation; unknown or exhausted checks
  are structured results distinct from rejection and malformed declarations
- [ ] Normalization preserves denotation and terminates; confluence or uniqueness
  if canonical forms are promised
- [ ] Preservation and progress for the typed core, including structured errors,
  effects and the unannotated boundary
- [ ] Type-time evaluation performs no run-time effects and is deterministic under
  its declared inputs; separate resource-bounded failure from termination
- [ ] Inherited constraints survive composition and parent order cannot change a
  successful result; defaults and override conflicts under their own rules
- [ ] Serialization/reflection preserve meaning, including snapshots of suspended
  execution and captured predicates
- [ ] Mechanize the core in a chosen proof assistant, recording assumptions,
  trusted components and the correspondence with the Rust implementation
- [ ] Reproducible algebra-law, generated-counterexample and differential checks
  through `./manage.py`, with minimized failures kept as regressions
  - [x] Subtype laws over a generated type pool (`type_algebra`, including
    `tests/suites/type_laws.py`)
- [ ] Proof checking discoverable through `./manage.py`; a changed semantic rule
  updates proofs and executable cases together

### Type classes and inheritance

An abstract class is an incomplete description: fields fixed, defaulted, or
demanded and left open. Inheriting composes descriptions; a concrete type has
nothing open. Classes are small and combined freely rather than arranged in a
deep tree. The merge rules are the heart: few, written down, deterministic, and
they refuse to guess. An unresolved ambiguity is an error, never a quiet winner.

The implemented merge, membership and provenance contracts are in
[LANGUAGE.md](LANGUAGE.md#classes-machines-and-drift), with `class_*`,
`types_class_membership`, `classes` and `dogfood_class_conflict*` evidence.

- [ ] A class is a type value: everything under first-class types applies to it
- [ ] The inherited result emits as a plain flattened type that reads as hand-written
- [ ] Conflict errors give the field and the path and line of each disagreeing
  declaration (today: class names), with every conflict reported in one pass
- [ ] An override violating a parent's field type or constraint blames the
  override and names the parent
- [ ] Provenance records each field's source as a root-relative path with line,
  shows what lost and to what, records parametric instantiation arguments,
  round-trips, and does not make the resolved type harder to read or diff

### Composition over inheritance — deferred

Take the Smalltalk intuition with a small pure core: an object is readable data
with behavior, and message application is a function of receiver and arguments.
These are workload ideas, not a commitment to object syntax or dispatch. First
demonstrate where ordinary maps, explicit receiver arguments and functions fall short.

- [ ] Objects from immutable records and existing first-class functions; message
  application is explicit receiver/name/arguments lookup with one documented
  `self` binding rule; transitions return new values
- [ ] Explicit capability composition, delegation and adaptation (select, rename,
  exclude): disjoint members combine, shared members need agreement or explicit
  resolution, no hidden superclass chain
- [ ] Polymorphism through a shared message contract checked by the type algebra;
  behavior inspectable as data with structured errors for missing or conflicting messages
- [ ] Composed behavior survives versioned snapshots; composition laws (identity,
  associativity, conflict behavior) documented with golden cases; one small pure
  object demonstrated without inheritance or a parallel method evaluator

### Machine configs as type-time types

A typed desired machine description, resolved without machine contact before
observation and application. The implemented operations stay distinct: class
realization fills defaults and validates; membership checks allowed values;
convergence compares configured values with observations and preserves unmanaged
extras. **An empty plan is not membership in a closed class.** Each supported
workload must establish freshness, idempotence and recovery with independent
observations.

Complete within bounds: `std:machine` vocabulary (`std_machine`); pure
`drift`/`converge` over supplied data emitting canonical field-ordered `set`
steps, with extra observed fields reported in `drift.extra` and never removed
(`machine_fleet`, `convergence_policy`); the nginx class realizes defaults and
constraints purely and rejects incomplete, invalid or effectful declarations
before observation, with `nginx.resolve` returning complete values and
`nginx.explain` adding provenance (`nginx_types`); opaque `secret(ref)` handles
resolved only while dispatching a consuming effect (`secret_effects`,
`ssh_host`). Section 11 owns application, recovery and secrets in operation.

- [ ] A machine config is a concrete type inheriting from abstract machine
  classes, fully resolved at type time
  - [ ] An unfilled or conflicting field fails at type time with the class errors above
  - [ ] No machine or network contact during resolution, enforced by the
    type-time contract rather than convention
  - [ ] Machine-only facts are typed inputs to realization, never read during
    resolution (bounded evidence: `host_facts`, section 11)
- [ ] The resolved config serializes to a complete flattened description that
  diffs well: stable order and formatting, a one-field class change is a one-line
  change per inheriting machine, provenance separable or opt-in
- [ ] Reproducible resolution: pinned imports recorded in the resolved config,
  Helix and state-format versions recorded, byte-identical output on two machines
- [ ] Fleet-level type-time checks: a fleet is a typed collection of configs,
  constraints are ordinary predicates, a violation names every machine involved
  with paths, all violations in one pass
- [ ] Realization as an explicit step producing a plan as data from a typed
  observed state; any machine-satisfaction relation beyond convergence needs its
  own contract
- [ ] Applying a plan: each step is an explicit effect recorded before it runs,
  resumes from the pending step, is idempotent, and leaves a fresh plan empty
- [ ] Drift in both directions as data, per field, with the type's provenance

---

## 9. Dogfooding milestones

Executable examples and goldens do not establish adoption. Record actual use,
friction and fallbacks; admit improvements through section 12. The defining
workload is the selected real playbook migration, not an accumulation of examples.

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
do not turn its fixed workflow into a public language capability. Migration ideas
are candidates, not architectural obligations. Success is useful responsibility and
language feedback, not code volume. Preserve an independent build bootstrap and
independent host failure detection.

Existing dogfood responsibilities and their contracts are discoverable in
`LIBRARY.md` and the test evidence. Host code retains build bootstrap, authority,
process supervision and independent failure detection. Type checking and class
realization remain deferred for migration until a measured caller justifies it.

Candidate migrations include formatting, static analysis and pure test or tooling
policy. Each needs a concrete benefit and must preserve independent oracles;
quadratic immutable copying can limit realistic input sizes. These are leads, not
commitments.

**Migration bar:** move one complete responsibility at a time. The Helix module
becomes authoritative, production callers use it, and the replaced host policy
is removed; a forwarding wrapper does not count. Preserve public syntax,
structured errors, locations and state round trips, with parity shown through
focused assertions, serialized-contract goldens, malformed-input coverage and
realistic sizes. Never leave two
policy engines. Defer a self-interpreter or YAML parser rewrite until lossless
graph reflection, explicit continuations and bootstrap recovery make it a
concrete improvement.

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

### Qualified workloads — complete within their operator contracts

Each claim is bounded by its operator contract; none is general machine management.

- **Docker nginx** (`docker_nginx`, `ssh_nginx`, `nginx_types`;
  [contract](tests/fixtures/docker_nginx/README.md), local and SSH qualification
  records beside it). The committed records predate the `std:helper` framing
  migration; current-source requalification remains open in section 12. One
  readable configuration installs nginx, manages
  configuration and content, and keeps it serving inside one digest-pinned
  Debian container. Scenarios in the historical qualification: clean preview, first application,
  repeated no-op, configuration and content updates, independent and combined
  drift, invalid configuration/input, stale review, missing authority, package/
  file/service failure, false-success commands, timeout/cancellation, controller
  death with fresh reconciliation, explicit removal and container lifecycle.
  Over SSH, a controller killed after a remote mutation is recovered by
  refusing uncertain replay and reconciling the exact request. Not established:
  systemd or boot persistence, concurrent controllers, multi-file transactions,
  rollback, arbitrary-host bootstrap.
- **Typed Debian resources** (`std:linux`, `docker_linux`;
  [contract](tests/fixtures/docker_linux/README.md)). Groups, users,
  exact-version packages (an installer layer keyed by manager; only `apt` is
  defined), directories, files and symlinks. Prerequisites derive
  into a validated, reviewed dependency graph; explicit `state: absent` removes
  in reverse order and omission never deletes; a failed resource skips exactly
  its transitive dependents. Two container-resident controllers configure each
  other over pinned SSH. Service management is additionally exercised for the
  OpenSSH chain in the booted systemd fixture below. Not established: general
  service support, boot persistence, templates,
  cron, firewall, concurrent-controller or fleet recovery.
- **Typed facts** (`std:facts`, `host_facts`, `docker_facts`, `docker_systemd`).
  Versioned schema with explicit `unknown`/`inaccessible` states; caller-granted
  read-only, uncached, bounded and selectable collection; custom facts;
  consumed facts recorded in the review so a plan goes stale when they change.
  Qualified on Ubuntu 26.10/x86_64 only; service facts only in the booted-systemd
  fixture.
- **Inventory** (`std:inventory`, `host_inventory`;
  [contract](HOST.md#host-inventory)). Typed hosts, groups, selections and
  explicit overrides with provenance; dynamic inventory is a validated explicit
  input. Connection descriptions confer no authority.
- **Provider contract and composition** (`std:provider`, `std:command`,
  `std:orchestration`; `provider_contract`, `command_provider`,
  `resource_composition`). Typed observe/plan/apply/verify with exact fresh
  review matching, unsupported-preview gates, explicit ownership and removal,
  and re-observed postconditions; guarded commands with no implied idempotence;
  validated dependencies and coalesced handlers. Callbacks are trusted
  implementations; revision identity is author-declared.
- **SSH adapter** (`ssh_host`; [contract](HOST.md#ssh-remote-commands)). Strict
  host-key verification against caller-supplied `known_hosts`, non-interactive
  key/agent authentication, jump hosts, connection reuse, caller-granted
  `become`, byte-exact argument/stdin/file transport (UTF-8 text up to the 1,000,000-byte effect ceiling),
  and prerequisite check/bootstrap by observation. Pre-session host-key,
  authentication and connection classifications parse OpenSSH diagnostics and
  are heuristic; reliable typed distinctions remain open below.
- **Long commands, journals, locks** (`long_commands`, `durable_effects`,
  `target_coordination`). Caller-controlled deadlines, capture budgets, progress,
  classified retries and process-group cancellation. Journals distinguish
  undispatched, completed and uncertain requests; read-only `checkpoint`
  reports pending work. A target lock excludes cooperating controllers in one
  shared lock domain and survives controller death until acknowledged.

### Open: one real host

- Selected: the [workstation OpenSSH migration](ANSIBLE_MIGRATION.md), a real generated-play
  responsibility with a declared initial scope and outstanding qualification.
- `docker_systemd` exercises its package, file and service chain on a normally
  booted Ubuntu 26.10 fixture, with independent package, file, effective SSH,
  service and connectivity observations. Preview, first apply, no-op, file and
  service drift, stale review and missing authority are covered; invalid
  configuration, partial failure, controller-death recovery and integration into
  the workstation workflow remain open. See the migration contract and
  [fixture evidence](tests/README.md#booted-systemd-target) for bounds.
- [ ] Replace one real configuration playbook end to end: declare package, managed
  file and service; observe, plan, review, apply and independently verify; a
  second run mutates nothing and introduced drift gets only the necessary repair.
  Declare the supported scope first.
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
  (remote fencing, partitions and nonparticipating writers: section 2)
- [ ] Declare compensations and irreversible operations explicitly; external
  rollback is never implied by immutable VM state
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
persist (`secret_effects`). Ordinary plaintext inputs and later secret-bearing
observations are outside that boundary.

- [ ] Inventory data stays separate from authority: credentials, escalation and
  provider capabilities remain caller grants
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
- [ ] Retire Ansible for a declared real workload after a documented migration
  trial: equivalent intended host state and operator-visible failures, routine
  changes and an interrupted deployment handled with Helix alone, and support
  claims kept aligned with tested implementation

---

## 12. Complexity backpressure and consolidation

Helix earns its complexity through readable programs, understandable execution
and completed real workloads. Small syntax, fewer Rust lines, more Helix code and
more checked boxes do not establish simplicity. Count the concepts a user must
learn, the interactions an implementer must preserve and the obligations an
operator must meet. Library APIs and data protocols carry these costs too.

### Admission and stopping rules

These apply continuously, including to features already listed above. Record the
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

The golden-test migration exposed a boundary mistake: fixed harness workflows
became public `golden_plan`/`golden_decision` APIs and host vetoes repeated their
decisions. Moving all checks back to Python removed the dogfood instead of fixing
its design. Compose ordinary assertions and reports in Helix, retain independent
host supervision and harness tests, and revise established ownership boundaries
when they obstruct that simpler design.

### Decisions from the completed nginx consolidation

The Docker nginx workload and consolidation audit are complete within the
qualification bounds in section 11. Contracts belong in `LANGUAGE.md`,
`LIBRARY.md` and `HOST.md`; the audit's history belongs in Git. Membership,
realization, subtyping and convergence remain distinct, as do provider lifecycle
and orchestration. Independent observations establish application outcomes.

- [ ] Requalify the migrated `std:nginx` helper framing with complete
  current-source Docker and SSH runs and update the committed qualification
  records. The SSH suite and local `invalid_config` scenario passed, but do not
  constitute complete current-source qualification.

---

## Open questions

Resolve these only when a concrete workload depends on them; section 12 controls
admission.

- [ ] How should secret-bearing observations and external secret managers extend
  the opaque-input boundary without persisting plaintext (section 11)?
- [ ] Which recovery and target-coordination guarantees does the selected
  [workstation OpenSSH migration](ANSIBLE_MIGRATION.md) require in practice?

Decided in [LANGUAGE.md](LANGUAGE.md): actor declarations, explicit effect
yield, opt-in annotations, type-time regions, structural class membership and
merge rules. Executable persistence uses versioned snapshots; inspection and
pure failed-run recovery remain separate formats.
