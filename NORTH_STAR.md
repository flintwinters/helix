# North star

**North star:** A person or agent can use Helix to specify, review and safely
apply a real machine configuration, then understand and resume the work from
readable saved state when something goes wrong.

The proving ground is a declared real playbook migration: an operator can carry
out routine changes and recover an interrupted deployment with Helix alone,
within a scope qualified by independent observations. The selected [workstation
OpenSSH migration](ANSIBLE_MIGRATION.md) is not yet completed. Existing Docker and SSH fixtures are evidence for
bounded pieces of this outcome, not evidence that the north star has been reached.

This outcome joins the language, types, errors, tooling, providers and runtime:
configuration is expressed and validated as ordinary Helix data; effects require
caller authority and review; execution and uncertainty remain legible; recovery
respects the actual external boundary. Agents should be able to discover and use
these facilities, and learn from failures. Daily scripting and dogfooding expose
friction in the same language and help make the defining workflow practical.

**Decision filter:** Prefer work that removes a demonstrated obstacle to that
end-to-end workflow, its trustworthy recovery, or its independent qualification.
Use the selected migration and its declared scope to guide provider coverage.
Defer capabilities without a concrete connection to the active workload;
retain correctness, security and diagnostic repairs. When alternatives compete,
prefer the one that reduces concepts and obligations across the whole workflow,
subject to the contracts and admission rules in section 12. A completed feature,
fixture or benchmark is progress only for the specific evidence it supplies.

