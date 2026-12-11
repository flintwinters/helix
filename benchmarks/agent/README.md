# Agent usability measurements

`./manage.py quality agent-bench` owns model coding experiments; use its help
for commands. `./manage.py test --suite agent_bench` verifies the harness offline.
Paid model calls are explicit experiments, never part of the default suite.

The [catalog](catalog.yaml) indexes checked-in reports and consequential
improvements. Reports own measurements, configuration, provenance and limits;
raw conversations and workspaces may only exist in ignored `runtime/agent-bench/`
directories and may be absent from another checkout. Add completed runs and
consequential improvements to the catalog, then regenerate the review with
`./manage.py quality agent-bench review`. The offline suite checks coverage.

Compare runs only after checking task fingerprints, protocol, prompts, model,
revision, binary and execution environment. Small samples and changes in several
of these at once do not establish causation. Protocol v6 changed public-test
feedback and discovery from v5; earlier protocols also used different submission
and workspace workflows. The catalog records known limitations and unavailable
runs. Prompt clarifications after the local 55-task v5 run have not been
remeasured. Individual results and qualification belong to their reports, not a
single aggregate claim about agent performance.
