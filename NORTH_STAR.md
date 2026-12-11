# North star

**North star:** Make computation and its execution understandable and usable as
data, so people and agents can express, inspect, carry out and recover real work
with confidence.

Helix brings programs, values and execution state into a readable, composable
model. Work should be reviewable before it acts, authority explicit at external
boundaries, and progress, failures and uncertainty visible throughout execution.
Saved state should support understanding and resumption within its actual
guarantees; it does not by itself undo or reproduce the outside world. Language,
types, errors, tooling and runtime all serve this outcome.

Real use tests whether these ideas work together. The current proving ground is
the [workstation OpenSSH migration](ANSIBLE_MIGRATION.md): a declared workload
whose operation and recovery require independent qualification. It is not yet
complete, and existing fixtures establish only their bounded outcomes. Other
workflows, including daily scripting and development dogfooding, expose friction
and can inform the direction without implying general support.

**Decision filter:** Prefer work that makes real workflows more expressive,
understandable or trustworthy, grounded in demonstrated needs and evidence.
Use the active workload to focus implementation and qualification, while
retaining correctness, security and diagnostic repairs. Prefer fewer concepts
and obligations across the whole workflow, subject to the
[charter's admission rules](CHARTER.md#12-complexity-backpressure-and-consolidation).
A feature, fixture or benchmark establishes only the specific evidence it
supplies.
