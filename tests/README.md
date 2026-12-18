# Testing Helix

Run commands from the repository root. Tests require Python 3.10+, PyYAML, and Rust with Cargo.
The `effects` suite also requires `curl`, `/bin/echo`, `/bin/sh`, and permission
to bind a local loopback HTTP listener. Its files and process fixtures stay under
the project's `runtime/` directory.
The `ssh_host` suite requires the OpenSSH client, `ssh-keygen`, `ssh-agent` and `sshd` binaries (it fails with a diagnostic when absent) and starts
unprivileged loopback servers on free ports under `runtime/`; connection-reuse checks place sockets under `XDG_RUNTIME_DIR` because NFS cannot link sockets.
SSH escalation acceptance: `HELIX_SSH_DOCKER=1 ./manage.py test --suite ssh_host` provisions a disposable Debian SSH target using `sudo -n docker`. It checks separate connection/root identities, stdin and exit 255, root-owned file transfer, and sudo-policy denial, then removes its container and image. Ordinary `ssh_host` tests require no controller sudo privilege.

The `long_commands` suite requires Linux process groups and `/proc`, and exercises
real child processes with Python and `/bin/sh` (with `sleep` on PATH). It includes one operation lasting longer than
ten seconds; its derived test context allows twenty seconds per invocation.
The Unix public-host tests in `library` also use `/bin/sh` and `/bin/sleep` to
verify callback cleanup and cancellation through the Rust API.

```sh
./manage.py test --describe                  # discover suites and their contracts
./manage.py test --suite golden --suite cli  # select suites
./manage.py test --suite golden --case 'types_*'  # focus on a fixture family
./manage.py test                            # run all suites
```

For `golden` and `robustness`, repeat `--case GLOB` to select the union of matching
fixture stems or repository-relative paths (for example `tests/check/*.yaml`).
Quote globs to keep the shell from expanding them. Every pattern must match an
input; typos fail before building. Filters require explicit golden/robustness
suite selection and also restrict `--bless` to the selected golden expectations.
Selected cases retain discovery order and use the existing `--jobs` workers.

Test runs default to one line per suite and a final outcome/count summary.
Case counts, rewritten expectations, skip reasons, stderr warnings, and failing
suite diagnostics remain visible. Successful stdout is available with
`./manage.py --format=yaml test ...`, which emits the complete versioned YAML
report with per-suite status, failures, captured streams, and execution metadata.
Failure messages retain replay commands and artifact paths. Discovery is scoped
text by default; `--format=yaml` opts into structured discovery. Usage/selection
errors go to stderr and exit 2 in either format. Compilation failures report the
build phase before tests run.

## Layout

- `suites/`: Python suite drivers (`./manage.py test --describe` lists them).
- `cases/`: golden programs with `*.expected.yaml` beside each; `cases/modules/` holds
  import targets (including vendored versions), not standalone cases.
- `check/`: golden fixtures evaluated through `check --evaluate`.
- `dogfood/`: standalone `std:test` modules run by the `dogfood` suite.
- `programs/`: workload programs that suites run against real hosts or Docker; no
  expectation files. `programs/vendor/` holds versioned modules they import.
- `fixtures/`: non-program inputs: saved snapshots per format version, lowering
  shapes (`fast/`), Docker contexts and `speed-baseline.yaml`.
- `*.rs`: Rust integration tests (`execution*` in `execution`, the rest in `library`).

## Rerun failed suites

Save the versioned YAML report, then use it to retry failed suites in the current
checkout, preserving any explicit fixture selection:

```sh
./manage.py --format=yaml test --suite golden --case types_reflection_inverse > runtime/test-report.yaml
./manage.py --format=yaml test --rerun-failed runtime/test-report.yaml > runtime/test-rerun.yaml
```

The rerun leaves the input report unchanged. It selects failed suites through
`tooling/test_policy.yaml` and uses the ordinary planner for order and prerequisites.
A failed `standard_library` prerequisite selects its recorded, non-skipped golden
or robustness companions, even if those companions passed. A report with no
failures produces an empty successful report without building; it never means
“run everything.” Historical stdout, stderr and failure messages stay out of the
Helix selection input.

Filtered golden/robustness results record exact repository-relative `case_paths`
beside their case count. Reruns preserve each suite's own selection, including
companions selected by a failed standard-library prerequisite, and retain it in
the next report. A missing recorded fixture fails before building; selections
never silently expand or drop unavailable inputs. Unfiltered results and legacy
reports without `case_paths` retry the whole current suite. Source revisions are
not recorded, so retries use current source and dependencies.

Reports must be internally consistent version-1 test reports with current suite
names. Invalid reports fail before building. Current readers accept legacy
reports; older strict readers reject the added optional `case_paths` field. `--jobs`
is allowed; `--suite`, `--case`, `--bless` and discovery options cannot be combined
with `--rerun-failed`. Blessing is never inherited. A failed Docker or orchestration
entry requires an explicit retry after reviewing its diagnostic; the report does
not grant infrastructure authority or repair a failed interpreter. Ordinary
`--suite startup` remains available without building Helix.

## Test execution context

`manage.py` builds and snapshots the interpreter before running contracts.
`tooling/test_runner.py` owns fixture execution and the immutable `TestContext`
passed to each suite: repository root, executable, timeout, fixture directories,
and process callback. Override execution for a fixture or compiled mutant with
`dataclasses.replace(context, ...)`; never patch the entrypoint module or change a
shared executable setting. The context captures `HELIX_TEST_TIMEOUT` once per run.
Its process callback follows `subprocess.run` and supports isolated fault injection.
Suite callbacks must return a list of failure strings (`[]` means success).
Invalid returns become suite failures with captured output, and later suites
continue. Interpreter launch errors become failed process observations, allowing
aggregation fallback to retain completed results and recorded case selections.
Fixture discovery requires every configured directory to exist and contain runnable
YAML inputs; an absent corpus cannot become a passing zero-case suite. Golden and
robustness plans validate discovery before executing suites, including filtered
selections. Nonfixture plans and successful empty failure-reruns do not require
fixture discovery.
Robustness runs each stdin mutation from the original fixture directory so sibling
and transitive imports resolve as they do for the file. Mutation generation itself
keeps the normal repository context. Failure recipes retain the input and rebuild
through `manage.py`, then feed that input to the runtime from the original directory;
run recipes from the repository root. Replay depends on the original module files
and the current checkout, not a frozen dependency snapshot.

Text output flushes each completed suite result and its visible evidence before
the next suite starts. Final aggregation prints one summary and any additional
orchestration failure, without repeating completed results. Early suite statuses
describe host observations; they do not guarantee that final policy aggregation
will succeed. YAML remains silent until one complete versioned report is ready.
The harness verifies visibility and flushing at the next suite boundary without
timing sleeps, along with policy-failure fallback and unchanged YAML output.

Golden testing uses the general `std:test.table` and `equal` operations to compare
recorded observations: repeated executions, ordinary-root replay and exact expected
output. `tooling/test_checks.py` supplies named values to those existing operations;
it does not encode a golden-specific decision API. Python captures processes,
independently validates their terminal states, runs ordinary-data replays and owns
expectation-file writes. It consumes Helix assertion results without repeating
the equality decisions.
Function/machine inspection graphs are not replayable disk snapshots. Failures
retain input/output evidence and a concise diff. An explicit `--bless` writes only
after validation, determinism and any applicable round trip pass; failed checks
never update an expectation. CI refuses blessing. `--case` scopes which files can
be updated; review changed expectations with the ordinary Git diff.

Use full execution-state goldens when serialization or diagnostic structure is
itself observable. When a test only needs a few values, assert them directly and
return a focused result instead of snapshotting imported modules or helper
functions. Exact goldens have no textual/semantic change classification. The
`harness` suite injects invalid states, crashes, timeouts, nondeterminism, mismatches
and changed/failed replays to verify that these failures cannot be accepted or blessed.

Terminal CLI observations must carry usable diagnostic and effect-request
metadata. Error kinds/messages are strings and source positions are positive
integers; collected and single-error fields are both validated when supplied.
Pending effect IDs are nonnegative integers and operations are strings. Boolean
values do not count as integer metadata. Roots, error extensions and request
payloads remain arbitrary data. Both YAML loader paths and injected malformed
original/mutated robustness outputs exercise these checks; rejected outputs retain
their exact input, stdout and stderr. This is a CLI observation contract, not a
validator for arbitrary VM inspection states or restorable snapshots.

Mutation planning remains authoritative in `std:fuzz`. Before executing its
variants, the host verifies the promised line prefixes, line deletions and
five-character prefixes as source-interval coverage, plus the total work count.
It rejects missing or unsupported work without generating replacement variants.
Equivalent adjacent-span representations and plan order are accepted; independent
parity tests still enforce the library's exact ordering and duplicate frequencies.
Comparing source positions prevents repeated text from concealing an omitted
deletion. Generator failures retain their generated program, output and stderr
through the shared evidence writer, fail the affected fixture, and allow other
selected fixtures to continue. Empty source still requires an empty plan.

Suite selection, ordering, prerequisite insertion, blessing skips and report
aggregation live in `tooling/test_policy.yaml`. Aggregation sums per-suite failure
counts while retaining the original messages and logs in each result; it does not
construct a second flattened failure list. The Python runner executes its
plan and supplies captured observations; it independently rejects missing or
unauthorized work, altered evidence and false-success responses. Live responses
and saved reports share the same row validation, including exact integer counts
and boolean blessing metadata; Python-equal replacements such as `1` and `true`
cannot silently change the report schema. The `harness`
suite injects damaged policy responses, and `dogfood_test_orchestration` is the
golden contract for suite planning/reporting. Standalone startup checks remain build-free; discovery,
process concurrency, compilation and lint execution remain host responsibilities.
The public policy functions also use Helix input/result annotations for suite
lists, task records, observation metadata, compact retry selections and reports.
`harness` checks rejected inputs, preserved metadata and deliberately malformed
return values against those real annotations. The independent host checks still
own count/status consistency, retained evidence and execution authority. Runtime
shape checks do not prove the whole policy statically. The static suite mutates
the real policy to return an integer status, string exit code or misspelled literal
command and requires
field diagnostics before execution. Callback mutations also require a precise
unchecked obligation for an incompatible report callback over a possibly empty
list, and a definite diagnostic for a nonempty incompatible input. Collection
controls preserve empty-input callback skipping, declared output types and
conservative handling of unknown callbacks. Unknown higher-order operations and partially
proved results remain explicit `unchecked` obligations in
`runtime/static/tooling-test_policy.yaml`. Mutation sources and diagnostics are
retained in `runtime/static/policy-mutations/`.

The charter acceptance cases `host_inventory`, `provider_contract`,
`command_provider`, `resource_composition` and `resource_composition_module`
freeze deterministic plans, structured failures and callback reports. Their named
acceptance suites independently check actual host observations and mutations.
`long_commands` freezes the pending request and is also performed by its suite
with a caller-owned extended deadline; retry/cancellation/output budgets remain
host policy tested with real subprocesses. `shape_defaults` fixes default
parent merging, explicit overrides, conflicting-parent diagnostics and their
separation from membership. `shape_collection_overrides` covers whole-value
replacement and explicit list/map composition; `types_refinement_composition`
covers stacked predicates across the existing type formers, and
`types_violation_order` fixes nested diagnostic traversal order.
`types_refinement_failures` separates rejection from predicates that return
non-booleans or raise; `shape_parent_merging_depth` covers deep parent merging, parent
order independence and shapes used as ordinary type values;
`types_shape_first_class` passes a shape through every first-class type operation. `shapes` and
`shape_constraints` fix override blame and the parents named by value misfits and
inherited constraint failures.

## Testing contracts and known gaps

All checks run through `./manage.py test`; no separate Python launchers are needed.
Golden and robustness cases use four workers by default; `--jobs N` controls case
concurrency (`--jobs 1` runs serially). Results retain discovery order. Suites remain
serial because some capture process-wide output or patch dependencies; robustness
variants stream per case.
The default runs every suite. `HELIX_TEST_TIMEOUT` sets the per-interpreter timeout
in seconds (default 10). Fixtures and failure artifacts stay under this checkout's
ignored `runtime/` directory. Generated checks report fixed seeds; failures print
suite reproduction commands. Fuzz failures additionally retain minimized YAML and
its exact CLI command. Promote confirmed bugs to paired golden regression cases.

| Contract and exercised failure paths | Suite / authoritative fixtures | Known gaps |
| --- | --- | --- |
| Explicit call/reference/literal forms, style-independent scalar meaning, canonical map order, standard tags and acyclic aliases | `yaml_model`; `tests/suites/yaml_model.py` | Cyclic aliases, custom tags and non-string keys are deliberately unsupported |
| Language results, structured errors, deterministic output, saved-root fixpoints | `golden`; `tests/cases/`, `tests/check/` | Not every builtin/type/arity combination has a case |
| First-class type regions, phase-local errors, computed-head preflight, run/check scheduling, retained inputs, linked modules and bounded evaluation | `type_time`, `execution`; `tests/suites/type_time.py`, `tests/execution.rs` and phase goldens | Preflight proves parameter independence conservatively; check collects reached work; loading/confinement precede evaluation |
| Typed operational inventory, explicit override provenance, host/group selection and exclusions, dynamic input validation and structured rejection; resolved targets confer no authority (recording `ssh`/probe executables observe that ungranted targets launch nothing and granted SSH uses only the grant's destination) | `host_inventory`; `tests/suites/host_inventory.py` | Target resolution is pure; connection adapters and host discovery execute separately; authority checked for SSH and local commands only |
| Resource dependency preflight, changed-only coalesced handlers, failure gating, typed pinned modules and callback continuation without replay | `resource_composition`; `library`; `tests/suites/resource_composition.py`; `tests/vm.rs` | Sequential composition through ordinary functions and effects; not resource-provider implementation or durable recovery |
| Typed provider lifecycle, pure previews, fresh plan matching, explicit removal and verified file mutations | `provider_contract`; `type_algebra`; `tests/suites/provider_contract.py` | Independent host-state checks cover no-op application, drift repair and partial failures; no production provider/platform qualification or durable recovery |
| Guarded command resources, explicit change/failure predicates, fresh reviews and verified postconditions | `command_provider`; `tests/suites/command_provider.py` | Real local subprocesses and independent file assertions; no SSH transport, inferred idempotence or rollback |
| Truncations and deletions produce structured states, no crashes | `robustness`; every golden source | Finite mutations are not a proof of panic freedom |
| Discovery pairs, invalid states, timeout/crash detection, wrong golden results, broken reload comparison | `harness`; synthetic fixtures and subprocess faults | Compiled faults are checked by `mutants` |
| Usage errors, inaccessible files, run/check files versus stdin, discovery, and recovery | `cli` | Language and project CLIs support successful help |
| Inline/stdin programs, raw string output, YAML round trips, structured stderr and shell pipes | `pipeline`; `tests/suites/pipeline.py` | No platform-wide shell matrix |
| Function declaration locations, imported call chains, caught errors and re-raised causes | `errors`; `tests/suites/errors.py` | Pure recovery; no effect or suspended-call diagnostics |
| Integer expression trees versus Python, list sums/reversal laws, Unicode/nested literal save cycles | `generated`; seed 714209 | Bounded integers and exact binary fractions; general float/callable generation remains open |
| YAML toolkit scalar types, block/flow syntax, Unicode/controls, rejection cases, deterministic mutations, nested paths and parser bounds | `dogfood`; `tests/dogfood/yaml/` | Helix data subset supports bounded acyclic aliases and standard tags; cyclic aliases, custom tags and non-string keys are rejected |
| Helix assertions, bounded collection laws, nested reports, runner failures | `dogfood`; `tests/dogfood/` | Explicit finite samples; no automatic random generation or shrinking |
| Checked transformations, stale reviews, retained promise strengthening and checkpoint migration | `dogfood`; `tests/dogfood/transform*.yaml`; `golden` (`transform_review`); `snapshots` | Concrete transitions and caller promises only; receipts are ordinary, noncryptographic evidence, and machine bundles require executable snapshots |
| Shared import dependencies, cycles, missing/malformed files, isolation and imported blame | `imports`; generated file trees | Symlink/path-platform combinations not exhaustive |
| Versioned executable continuations, embedded imports, live-local edits, compatibility and damaged snapshots | `snapshots`; public `library` boundary tests | Bounded format; inspection is separate, and arbitrary source edits do not invalidate memoized work |
| Pure shape defaults, merged constraints, provenance and equivalent nginx plans | `nginx_types`; `docker_nginx` baseline | One supported workload; not general machine-type membership or fleet realization |
| Different journals targeting one lock domain, live-owner exclusion and crash-marker recovery | `target_coordination` | Cooperating controllers and working shared Unix locks; no remote fencing or implicit mutator quiescence |
| Opaque secret delivery, transformed-output suppression, timeout failures and durable reconciliation | `secret_effects`, `ssh_host` | Caller-granted host inputs; ordinary plaintext and external program behavior are outside this boundary |
| Derived and promise-enforced closed/bound/open dependencies; closed snapshot and bound journal moved and finished elsewhere; refused computed operations | `dependency_closure` | Over-approximates from all embedded code; environment contents are not captured, and open operations stay unenumerated |
| Controller death, live read-only journal inspection, uncertain effects, exact-request reconciliation and fresh grants | `durable_effects` | One caller-owned journal; no distributed target lock or exactly-once external execution |
| Local/SSH nginx convergence, no-op, drift, stale reviews and durable recovery on a disposable host | Opt-in `ssh_nginx`; committed SSH qualification record | Pinned Debian container/root/helper combination, not general remote provisioning |
| Independent VMs, repeated run, terminal failures, successful and failing check | `library`; `tests/vm.rs` | Versioned restoration is checked separately by `snapshots` and the public snapshot boundary tests |
| Quoted/block scalars, nested lookup, duplicate-key rejection, unsupported YAML constructs, precise source blame | `parser` | Parent-link consequences checked through nested lexical lookup and precise paths/spans; no graph-internal API exposed |
| Token mutations across parsing/linking/evaluation/emission, deletion minimization | `fuzz`; seed 901723 | Bounded 200 samples; not coverage-guided fuzzing |
| 1,001 / 4,001 / 10,001-node flat arithmetic maps | `scale` | `memory` adds peak RSS and broad scaling thresholds; no historical statistical baseline |
| Every registered actor: independent result witness, declared arity boundaries, applicable wrong types and error blame | `semantics`; `tests/suites/semantics.py`; `runtime/coverage/actors.yaml` | Finite scenarios; unrestricted operands have no wrong-type case; not every argument-position/type cross-product |
| Captures, recursion, nested callbacks, lazy recovery and memoization composed together | `dogfood`; `tests/dogfood/interactions.yaml` | Pure recovery only; no suspended continuations |
| Generated core types and values versus the [type core](../LANGUAGE.md#type-core) oracle: membership agreement, `subtype` soundness, completeness on explicit finite types, descriptor emission round trip; minimized counterexamples replayed from `tests/fixtures/type_core/regressions.yaml` | `type_core`; `tests/suites/type_core.py` | Fixed seed and bounded pools over the core fragment only (no refinements, constraints or function types); tested correspondence, not a proof |
| Nested lists/maps/records/unions versus the type-core membership oracle, invalid declarations, ordered violations, diamonds, explicit/default provenance and constraint revalidation | `type_algebra`; `tests/suites/type_algebra.py` | Finite implemented fragment, plus generated `type_laws` checks of reflexivity, transitivity, union/intersection bounds, commutativity, idempotence, absorption and top/bottom identities over a finite pool, and associativity over a smaller sample, with soundness against membership witnesses; these are executable checks, not proofs; section 8 still owns stronger algebra and proof obligations |
| Immutable steps versus run, retained pause points, nested machines, type phases, constraints, unwinding and host payload allocation growth | `execution`; `tests/execution.rs`, `tests/execution_memory.rs` | Named inspection is not a disk snapshot format; allocation checks bound growth rather than allocator-specific fixed overhead |
| Accepted/rejected syntax, graph, recursion, iteration and computed-growth boundaries | `resources`; computed-growth golden cases; `library` | Budgets are not a byte-exact heap quota; source reads precede limits |
| Embedded-only and confined file imports, traversal, symlinks, transitive and uncalled imports | `permissions`; `library` | Path authorization assumes no hostile concurrent directory replacement |
| Host file, environment, stream, command, HTTP, clock, random and SQLite effects; capability denial, ATTACH denial, deterministic runs and symlink escapes | `effects`; `tests/cases/effects_world.yaml` | Uses local HTTP and subprocess adapters; grants do not provide OS isolation |
| Extended deadlines, cumulative output bounds, metadata progress, classified retries, SIGINT/SIGTERM cancellation and descendant liveness | `long_commands`; `tests/suites/long_commands.py` | Linux local synchronous commands; no SIGKILL recovery, detached-process containment or remote execution |
| SSH remote commands, strict host keys, exact argument/stdin/file transfer, jump hops, agent auth, connection reuse, classified failures and `std:ssh` prerequisite bootstrap | `ssh_host`; `tests/suites/ssh_host.py` | Unprivileged loopback `sshd` with throwaway keys; opt-in Docker target qualifies sudo and root-owned files; reuse needs a local-filesystem `XDG_RUNTIME_DIR` |
| Pending effects, completion records, failure cleanup, external interruption and resumption without repeating completed requests | `execution`; `tests/execution.rs` | In-memory continuations only; retained branches require explicit host handling and are not globally deduplicated |
| Actual compiled arithmetic, source-column, serialization and call-syntax faults rejected by existing suites | `mutants`; `runtime/mutants/` | Four targeted mutations, not a general mutation score |
| Growing graphs and constant-state 999/99,999-step loops, interpreter peak RSS and environment | `memory`; `runtime/memory/` | Linux + GNU time; broad operational thresholds, not a universal memory bound |

These are executable branch scenarios and failure-path contracts, not compiler
branch-coverage percentages. No instrumented Rust branch report exists yet; do not
infer exhaustive coverage from case counts. The scale suite measures debug CLI execution including Python YAML decoding.
It requires the largest workload to finish within one second, in addition
to the subprocess timeout. The measurement is evidence for this
workload, not a universal runtime guarantee.

Automatic CI triggers are disabled; the workflow declares only manual dispatch.
When enabled and manually dispatched, it runs all suites, including `type_time`,
`errors`, robustness, fuzz, scale, memory, and mutants. Failed runs upload `runtime/`
artifacts. Explicit Bash enables pipeline
failure propagation through `tee`, retaining the test log while failing the job.
Local timing evidence does not establish hosted CI timing guarantees.

## Dogfooded test modules

`./manage.py test --suite dogfood` discovers `tests/dogfood/**/*.yaml`.
Each module exports a `report` built with `std:test`. Assertions, tables,
properties, and nested failure aggregation run inside Helix; Python discovers
files, checks process/state integrity, and saves replayable inputs and states
under `runtime/dogfood/`. This suite is part of the fast CI step and the default test run.

Start a new module from [string_slices.yaml](dogfood/string_slices.yaml), a small
property test, or [reports.yaml](dogfood/reports.yaml) for named cases and
assertions. These executable examples are checked by the same suite; no
expected-state file is needed. Calls use `!call [...]` and references use
`!ref name`; a plain YAML list is data.

The runner applies `t.require_pass` to the exported report, so captured failures
fail the command while retaining later case results and nested error data.
See [collections.yaml](dogfood/collections.yaml) for bounded property samples and
composition of child reports. Use `{input: !ref variable}` to put an evaluated
binding into a case record; a plain scalar map value is literal data. Keep host-specific tests
in the Python contract suites and exact serialization contracts in golden cases.
The collection laws exhaust all 40 lists of length zero through three over
`{-1, 0, 1}`, including 200 split boundaries and an independent counting oracle
for sorting. Type laws cross scalar/container samples with primitive and constructed
types, check union membership, record derivation, and independently captured closures.
These are deterministic finite checks, not exhaustive language verification.

The bridge self-tests failing assertions, continued execution, missing reports,
and malformed modules on every dogfood run.

## Usage log

Every runtime invocation made through `./manage.py` (`run`, `eval`, `exec`, `cli`,
`perform`, `check`, ...) is recorded in `runtime/usage.sqlite3` (table `calls`: command,
argv, complete source text including stdin programs, stdout, stderr, exit code, duration,
caller). Analyse it with `./manage.py inspect usage` (summary), `--schema`, or read-only
`--sql 'SELECT ...'`. Output is teed without altering the child's descriptors; streams
attached to a terminal and the interactive `lsp`, `repl` and `watch` commands are stored
as NULL. `HELIX_USAGE_LOG=0` disables logging, `HELIX_USAGE_DB` relocates it,
`HELIX_AGENT` labels the caller (`claude-code` is inferred from `CLAUDECODE`). Test runs
do not log, and the installed `helix` binary or `target/` executables invoked directly
bypass the log. The log is written by `tooling/usage_log.yaml`, a Helix program using
`std:sqlite`, so a build is needed to log but not to report; a failed write only warns.

## Installing the CLI

`cargo install --path . --locked` installs `helix`. `helix --help` lists commands
(`repl`, `fmt`, `check`, `step`, `trace`, `inspect`, `watch`, `schema`, `lsp`);
`./manage.py --help-yaml` describes project tooling.
Exit codes: 0 success, 1 evaluation/validation failure, 2 invalid arguments or unreadable input.

Editor integration: `helix lsp` is a stdio LSP 3.17 server (full text sync, UTF-16
positions) publishing parse and static arity diagnostics and whole-document canonical
formatting. It never evaluates or opens imports; unsupported requests get MethodNotFound.
`helix schema` prints the JSON Schema for a YAML extension; it describes program shape
only, not dynamic Helix types. `helix fmt file.yaml` writes canonical source to stdout,
re-attaching comments by structural path and verifying source-graph equivalence of its
output. Protocol: https://microsoft.github.io/language-server-protocol/specifications/lsp/3.17/specification/

## Failure artifacts

The standard-library prerequisite independently compares embedded module discovery
(`std --yaml`) and `std MODULE --source` against a nonempty repository corpus. Successful responses must have
empty stderr; unknown modules must produce a usage error on stderr without stdout.
Failures retain both streams and expected output, with exact `runtime cli std`
replay commands in the shared artifact directories.

The inventory command keeps grouping policy in Helix while independently checking
clean completion and exact coverage of the host-observed files and directories.
It retains `runtime/inventory.input.yaml`, `inventory.state.yaml`, and
`inventory.stderr.txt`; rejected results also get unique replayable failure
artifacts. A contradictory state or altered counts/membership cannot be printed
as a successful inventory report.

Golden, robustness and minimized fuzz failures identify the source path and contract stage, show a
rerun command, and save complete output evidence under `runtime/test-failures/`.
Golden mismatches include a bounded unified diff. Round-trip and damaged-input
failures save their exact replay source; `check` replays retain check semantics.
Interpreter timeouts retain captured partial stdout and stderr, append a timeout
diagnostic, and remain failures even if the captured state looks complete. Byte
captures decode as UTF-8 with replacement for incomplete or invalid sequences.
Each failure gets a unique directory beneath its case and stage. Later reruns and
concurrent failures do not replace evidence referenced by earlier reports. Fuzz
artifacts retain the minimized input and its captured output; replay preserves
`check --evaluate` and the original input directory. Artifacts remain until the
containing `runtime/` files are explicitly removed.
Replay still uses the current executable, linked dependencies, and any original
fixture referenced by its command; captured artifacts are not a checkout snapshot.

## Resource checks and benchmarks

[Agent usability experiments](../benchmarks/agent/README.md) have a separate
protocol and an offline harness suite (`./manage.py test --suite agent_bench`).

`./manage.py test --suite resources --suite permissions --suite library` verifies accepted/rejected syntax and graph boundaries, call and iteration caps, growing values, dependency/import depth, source blame and permission escapes. The public VM tests also exercise guarded execution on Rust test threads, whose smaller stacks previously exposed a host stack overflow. These guards bound interpreter work and produced data; they do not promise constant memory for programs retaining growing state.

`type_algebra` also exercises bounded static/runtime result correspondence and
structural subtype certificates. The certificate suite checks rule trees independently,
compares accepted judgments with runtime subtype and finite membership witnesses, and
mutates rules, targets, choices and premises to test rejection. These are regression
evidence for a restricted fragment, not a formal proof of runtime soundness.
`dogfood` composes exhaustive finite domains with `std:test.property` under type time;
independent host observations cover malformed domains, numeric representation exclusions,
failed predicates and purity errors.

`semantics` records successful scenario counts per actor and rejects missing witnesses when the builtin registry changes. `type_algebra` checks independent membership judgments over nested descriptions and mixed values, plus ordered violations, shape diamonds, and numeric literal subtype implications with independent equality-class witnesses, and predicate identity across parent merging and reconstruction, and parent-order independence for distinguishable merged representations. This is evidence for the implemented structural fragment; section 8 retains normalization; formal soundness proofs are not pursued. Declarative contracts live in `declarative_diagnostics.py`, `declarative_violations.py`, `raw_defaults.py` and `annotation_evidence.py`, all reached through `type_algebra`: declaration-first default validation, individual argument and predicate blame, complete nested violation data, and bounded source-preserving evidence. `execution` tests retained annotation histories; `errors` tests source-based annotated recovery. The static suite checks literal YAML declarations and applies the production mutation generator to annotated source; it asserts explicit unresolved obligations rather than treating a clean diagnostic list as proof.

`memory` requires Linux and GNU `/usr/bin/time`. It measures only interpreter peak RSS (KiB), records platform/Python/debug-profile metadata, and saves exact sources and states. Workloads use 1,001/4,001/10,001-node arithmetic maps (each under two seconds and 192 MiB), with a broad 12x-plus-16-MiB scaling allowance, and compare 999 versus 99,999 constant-state iterations (at most 8 MiB extra RSS). The `scale` suite enforces a 0.8-second 10k-node bound, including Python YAML decoding. These tolerances catch large regressions while allowing allocator and host noise; they are not a historical statistical baseline. The manually dispatched full CI sweep runs these measurements and compiled mutation checks on Linux and uploads the reports even on success.

### Localizing slow evaluation

Run `./manage.py profile program.yaml` for a `helix.profile.v1` YAML report.
It separates load time from execution time and ranks evaluator sites by
transition count (`by_count`) and elapsed time inside the evaluator
(`by_time`). Rows give a source path, line, column, phase and the written actor
when there is one. Use counts to compare repeated work across revisions and
timing to find expensive evaluations with low counts. Timing is sampled around
each transition and includes measurement overhead. The run total also includes
VM bookkeeping and profiler work. Site timings are exclusive; continuations
without a reported site contribute to `other`.

Use `--top N` to expand each ranking (default 20) and `--limit N` to bound VM
advances (default 2,000,000). The profile stops at the first signal or error
and never grants host effects. An error or reached limit exits 1 and still
emits the report. Use the speed suite below for end-to-end regression
measurements. The profile contract runs through `./manage.py test --suite inspection`.

Speed benchmarks run through `./manage.py test --suite speed` and the default full
suite. They measure the debug-profile CLI, built at `opt-level = 1` with optimized dependencies per `Cargo.toml` (startup, loading, evaluation and emission),
excluding compilation and Python YAML decoding. Each workload gets one warmup
and five measured runs, checked against its expected result. Wide referenced mappings, arithmetic maps,
function loops, ASCII/Unicode slicing, and long-key map reads/replacements run
alongside actual `std:types.from_fields` reconstruction, `std:types.redeclare` over
16 concrete `std:machine` declarations, production test-report assembly, and
`std:fuzz.plan` over fixed Unicode/CRLF input and the `dogfood_testing` fixture.
Mutation benchmarks check the complete ordered span plan against an independent
Python line-boundary oracle, including duplicates; they measure planning rather
than execution of the generated mutations. The
machine workload checks complete descriptors, including defaults, fixed values,
provenance and parent names. A separate persisted 128-field shape measures
redeclaration of own required, optional and default fields without first building
the input through `from_fields`. Report inputs use the suite catalog with retained logs, mixed outcomes
and a failure-heavy variant; Python checks every output row and summary. The
workloads save raw samples, median/range, throughput, platform and binary hash to
`runtime/speed/report.yaml`; unique run directories retain inputs and states.
Report benchmarks also retain the imported policy source and its hash, since it
is not embedded in the executable. That implementation fingerprint is provenance,
not a history filter: policy changes are what these fixed workloads compare.
Replaying a saved input otherwise uses the current checkout and executable.
Every workload also gets a deterministic instruction count in separate untimed runs: `perf stat
instructions:u` when a probe shows it can count, otherwise callgrind (one exact run; the report
records the `counter` and `perf_unavailable` with the reason perf was passed over). Counted instructions are the regression signal: a median more than 2% above the
earliest five compatible runs of the same counter is `SLOWDOWN`, and repeat runs agree to
about 0.1% even on a busy host. Wall time is informational. When the host load per CPU exceeds
0.5 a wall-time change is reported as `unreliable: host busy` instead of flagged, and the
report records start/end load. Without any counter the suite falls back to wall time alone.
Wall-time reports flag `SLOWDOWN` when median time exceeds the earliest five compatible runs
by more than 20% and three median absolute deviations of observed noise. Matching
host, CPU model, libc, profile, sampling settings and workload source keep comparisons
relevant; the kernel release is deliberately excluded so routine upgrades keep pins
enforced, and a pin whose environment differs is reported as `pin_mismatch`;
the fixed early baseline reveals cumulative drift. Changing the Cargo dev profile changes `PROFILE` in `tests/suites/speed.py` and requires re-pinning. First runs establish history.
The two mutation-planning workloads pin median retired user-space instructions
(`perf stat -e instructions:u`, separate untimed runs) in
`tests/fixtures/speed-baseline.yaml`. Wall and CPU time both inflate on a busy host,
so they cannot carry a zero-tolerance gate. Counts vary by about 0.1%, so a pin is
the worst observed median plus 0.5% headroom. In a matching benchmark environment,
a median above it fails the suite, and so does a `perf` that cannot count there (install `perf`;
`kernel.perf_event_paranoid` at most 2); elsewhere an unusable `perf` falls back as above. A pinned workload whose source changed
fails until re-pinned. Historical flags for other comparisons are observational. Normal interpreter timeouts still apply. The manually dispatched full CI sweep includes this suite.

Workload epochs in `tests/suites/speed.py` separate fixed historical baselines.
Advance only the affected epochs after measured improvements, and retain the
historical reports.

Memory and compiled-mutation artifacts use unique per-run directories. Their root `report.yaml` files identify the latest run directory; concurrent runs cannot replace each other's inputs, RSS files or compiled binaries. Successful mutation runs remove their build target after retaining source/control logs.

Immutable execution profiles record run/step/checkpoint allocation counts and timings in `runtime/execution-profile.log`. Ordinary-data roots must remain emission fixpoints, including scalars and empty containers. Function and machine values use named object graphs and are checked through inspection and execution contracts rather than source reconstruction.

Daily tooling contracts are grouped into `static` (non-executing diagnostics,
source-format equivalence/idempotence, schema, LSP framing and local manual navigation), `interactive`
(REPL, transitive/missing import watch changes, local Cargo install),
and `inspection` (bounded stepping, trace parity and observational saved-state
validation). Their source witnesses live in `tests/cases/`; subprocess artifacts
stay in `runtime/`. Evaluation golden fixtures under `tests/check/` explicitly
use `check --evaluate`; plain `check` never evaluates a program. The static suite
also checks every production YAML module in `std/` and `tooling/`, retaining
reports in `runtime/static/`. Diagnostics fail the gate; `unchecked` obligations
remain visible and do not claim proven correctness. `./manage.py inspect coverage`
shares that measurement over `std/`, `tooling/` and `tests/` (expected outputs
excluded), counting unproved obligations per file and kind into
`runtime/static/coverage.yaml`; rejected test programs are counted, not failed. Structural controls cover optional
fields, unknown siblings/keys, literal data and secret handles; bounded annotation
controls cover long aliases, cycles and expanded descriptor limits. Literal-inference
controls cover UTF-8 byte boundaries, sequence alternatives, shared alias trees and
expanded field-name bytes, including independent errors beyond widened shapes. Local navigation
checks cover root Markdown manuals and this guide, including heading fragments
and legacy anchors; fixtures verify missing-file and missing-anchor detection.

Resource regressions grow function and machine capture graphs from shallow source until an enforced limit. They must emit structured errors and exit cleanly when releasing the retained graph. Public execution tests also release captured graphs on a small-stack thread and through thread-local teardown, preserving retained machine versions.

## Docker Linux acceptance

`./manage.py test --suite docker_linux` is the same kind of explicit Docker test for `std:linux`
(accounts, packages, directories, files, symlinks): baseline, updates, drift repair, explicit
removal, invalid input, stale reviews, failure gating, false success, authority and lifecycle,
each judged by an independent probe of actual container state. It reuses the nginx driver, pins and
cleanup. `HELIX_DOCKER_LINUX_SCENARIO` / `_REPEAT` / `_KEEP_FAILED` mirror the nginx selectors; see
the [fixture contract](fixtures/docker_linux/README.md). Pure planning is in the golden case
`linux_planning`; the default `harness` suite checks the independent oracle without Docker.
The `peers` scenario runs Helix controllers inside two containers that configure
each other over pinned SSH, then checks no-op convergence and targeted drift repair.
See the fixture contract for retaining and operating the successful pair.
Its adversarial matrix also covers all resource failure/false-success modes, exact file
bytes and partial replacement, real dpkg locks, seeded transitions, concurrent observations,
simultaneous peers, transport failures and durable controller-death recovery. Comma-separated
`HELIX_DOCKER_LINUX_SCENARIO` values select focused subsets; `_REPEAT` repeats them.

## Docker nginx acceptance

`./manage.py test --suite docker_nginx` is an explicit infrastructure test. The
ordinary default test plan reports it as skipped; explicitly selecting it requires
a working Docker CLI/daemon and fails if they are unavailable. Build inputs use
pinned Linux/amd64 image manifests, locked Rust dependencies and a dated Debian
package snapshot from `tests/fixtures/docker_nginx/versions.json`. The fixture
starts without nginx. The controller runs inside that container using only its
ordinary command effect grant; the host harness retains Docker authority.

Discover scenarios and replay commands with `./manage.py docker-nginx describe`.
The suite runs every scenario twice by default. For a focused iteration:

```sh
HELIX_DOCKER_NGINX_SCENARIO=baseline HELIX_DOCKER_NGINX_REPEAT=1 ./manage.py test --suite docker_nginx
HELIX_DOCKER_NGINX_KEEP_FAILED=1 ./manage.py test --suite docker_nginx
./manage.py docker-nginx cleanup RUN_ID
```

Run artifacts are under `runtime/docker-nginx/RUN_ID/`: Docker/image versions,
inputs, raw command output, independent OS observations, action traces, timings,
per-scenario outcomes and replay commands. Failure retention is explicit; ordinary
success, failure and cancellation remove only resources bearing that run's label.
Cleanup verifies labels again and retains evidence on disk. No Docker socket or
host-system mount enters the managed container; HTTP publication is loopback-only.
The first build requires registry, crates.io and Debian snapshot access.

The independent observer checks dpkg state, file bytes/ownership/mode, process
identity and HTTP output. Helix supplies desired-state resolution and planning;
Python never decides which mutations should implement a plan. PID 1 owns nginx
and reaps its children so the command host can clean up its own process groups.
This qualifies a local container process model, not systemd, SSH, fleet operation,
application rollback or restoration of serialized execution. Controller-death
cases start a fresh observed/reviewed application instead of replaying old effects.
The `harness` suite checks opt-in authorization, prerequisite failure, cleanup
ownership and independent-observer sensitivity without Docker.


Executable snapshots: `./manage.py test --suite snapshots --suite library
--suite execution` covers fresh-process restoration, edits to live parameters,
embedded imports after source removal, version/schema rejection, retained
branches and restoration at every transition of bounded nested-call, annotation,
predicate and iteration examples. Nested pure-call checkpoints are taken with the
stepwise transition function (`HELIX_NO_FAST`) and resumed by the default engine. The committed version-1 compatibility fixture
is independent of freshly generated snapshots. Existing inspection tests retain
their separate non-restorable format contract.

The fresh-process suite also checks byte-stable zero-step restoration and a
live-parameter edit whose unified diff changes only the argument value. A
120-item nested-call map resumes with independently checked arithmetic results;
its checkpoint exposes completed iteration output, active arguments and pending
call returns. A detached checkpoint finishes in another working directory after
both its original source and imported module have been removed. These are
bounded acceptance workloads, not a guarantee of small diffs for arbitrary
execution transitions or dependency invalidation after source edits.


The same `snapshots` and `library` suites qualify promised participant
communication: a client request and stateful server reply, fresh-process joint
restoration between acceptance and reply, duplicate delivery, retained branches,
receipt/participant consistency, unpromised participant rejection, and scheduler
fairness while another participant remains runnable. These tests restore the
complete coordinated system; they do not establish an independently checkpointed
remote transport or undo effects outside that system.

`./manage.py test --suite durable_effects` kills a real controller during a
command, independently observes its mutation, rejects concurrent journal use
and blind replay, checks exact-request reconciliation and fresh grants, and
verifies that completed effects and host exit status survive fresh processes.
The ordinary `effects` and `long_commands` suites continue to own host failure,
retry, cancellation and capability contracts shared by both controller modes.


## SSH nginx acceptance

`./manage.py test --suite ssh_nginx` qualifies the same nginx policy with an
external controller and a disposable SSH target. Like `docker_nginx`, it is
skipped by default and explicit selection fails when prerequisites are absent.
It requires Docker, an OpenSSH client and `ssh-keygen`; the pinned fixture image
adds OpenSSH server and Python before application, while nginx starts absent.
If Docker access requires noninteractive sudo, explicitly set
`HELIX_DOCKER_SUDO=1` for either infrastructure suite. The harness never infers
that authority; all Docker invocations, including cleanup, use the same choice.

The suite runs the local baseline, then SSH preview/review/apply, repeated no-op,
stale-review rejection, drift repair, denied authority and host-key rejection.
It kills the external controller after a remote configuration mutation, verifies
the installed files independently, refuses blind replay, reconciles the exact
uncertain request and resumes with fresh grants. Independent HTTP and action
observations prove activation and that the configuration mutation was not repeated.
Reports, checkpoint and command evidence stay under
`runtime/docker-nginx/RUN_ID/`; owned containers, networks and images are removed.
The disposable keys in those local artifacts are test credentials, never production
credentials. This is one Debian container/root/helper combination; it does not
qualify generic remote provisioning, target locking, fleet operation or secret
redaction. See the [operator contract](fixtures/docker_nginx/README.md#ssh-operation).

## Ubuntu facts qualification

All artifacts live under `runtime/`; all entrypoints use `manage.py`:

```sh
./manage.py test --suite host_facts
HELIX_DOCKER_SUDO=1 ./manage.py test --suite docker_facts
```

`host_facts` is a normal suite covering schemas, pure parsers, selector admission,
large package inventories against independent Python expectations, custom JSON
facts, partial failures, command budgets, pure configuration/review equality and the
exact grants of the read-only example (from refusals, without observing the host).
`docker_facts` is explicit opt-in authority for a digest-pinned Ubuntu 26.10 amd64
image. It reuses supervised Docker commands, SSH keys and label-owned cleanup;
checks local and real SSH observations independently; and exercises fixture
provider application, no-op repetition, timestamp independence, changed consumed
facts, unselected changes, denied observation and container recreation.
It installs fixture prerequisites before observation and verifies collection does
not change installed packages or the fixture resource. No collector is installed.
Qualification is isolated in the pinned container; no suite observes the developer
host, so results do not depend on the host OS. This container has no init, so its
`services` fact is expected to be `unsupported`; the
[booted systemd target](#booted-systemd-target) covers it. Other Ubuntu releases, Ubuntu Linux-resource management and Ansible migration are
outside this qualification. Inspect saved source/state and Docker command records
in `runtime/host-facts/` and `runtime/docker-facts/`.

## Booted systemd target

```sh
HELIX_DOCKER_SUDO=1 ./manage.py test --suite docker_systemd
```

`docker_systemd` is explicit opt-in. Runs selecting a Docker suite unmask and start a
masked `docker.service` and mask it again afterwards ([tooling/docker_daemon.py](../tooling/docker_daemon.py)). It builds
[its image](fixtures/docker_systemd/Dockerfile) from the Ubuntu 26.10 digest that
`docker_facts` pins (one `versions.json`) and boots `/sbin/init` as PID 1 until
`systemctl is-system-running` reports `running`; `degraded` fails. The container
is not privileged and holds no added capabilities or host mounts: systemd gets a
private cgroup namespace, `--security-opt writable-cgroups=true` and tmpfs mounts
for `/run`, `/run/lock` and `/tmp`. The suite asserts this from `docker inspect`.
`std:facts` `service_manager` and `services` are gathered locally and over real SSH
and must equal an independent `systemctl list-units` listing of running services.
Reintroducing the rejected `--json=short` flag makes it fail. It then runs the
[OpenSSH migration](../ANSIBLE_MIGRATION.md) workload: the suite purges `openssh-server`
(the image keeps apt lists and `.deb`s, so reinstall needs no network), and
`std:linux` via the `docker_linux` helper and program installs the pinned package,
the `00-workstation-password-login.conf` file and `ssh.service`, in that order. Observers
independent of Helix judge it: `dpkg-query`, `stat`/file bytes, `sshd -T`, `systemctl` and a real SSH login
(re-pinning the regenerated host key). Covered: preview changes nothing, first apply,
no-op rerun (no helper mutation), file drift repaired touching only the file, service
stopped and disabled repaired, a review for other desired state refused, and missing
command grant refused. Invalid policy content is refused by the file's `validate` command
(`sshd -t -f` on the staged fragment) before replacement: the report fails, installed
configuration still passes `sshd -t`, and a login succeeds after a restart. Not covered:
validation of the fragment combined with the rest of the installed configuration, reload
on change (the drift step still reloads by hand), partial failure and controller-death
recovery, and other versions or policies. The harness's `docker exec` path does not depend on sshd, so
purging it is safe.
`docker cp` cannot write into tmpfs mounts, so programs are copied under `/root`.

Native HTTP acceptance runs within `./manage.py test --suite effects`.
Independent clients exercise dynamic and binary responses, concurrent handlers,
serialized actors, JSON/SQLite restart, failures, promise enforcement and bounded
retention. Fixtures and progress artifacts stay under `runtime/`.

Source discovery and composable queries are exercised by `./manage.py test
--suite search`; streaming execution contracts also live in `--suite pipeline`.
The search suite creates its fixture projects under `runtime/`, exercises actual
OS pipelines and reports indexing timing observations. It covers typed paths,
literal boundaries, discovery completeness, imported effect findings, explicit
probes, changed-source refusal, Unicode regex and output before input EOF.
