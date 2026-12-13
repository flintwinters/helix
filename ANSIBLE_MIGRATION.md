# Workstation OpenSSH migration

The selected proving workload is the `openssh-server`, `password-login` and
`ssh.service` dependency chain in the workstation setup manifest, at source
revision `8e5aa5d8a9209c013f73361667bb73b40dc268c1`. That project generates
short-lived Ansible plays from its manifest and planner; there is no standalone
playbook to copy. The target is to replace Ansible execution for this complete
chain in the ordinary workstation reconciliation workflow, not to substitute a
new fixture for it or retire the rest of the workstation's Ansible backend.
Recheck the upstream revision and its contracts before implementing a cutover.

This choice exercises a real package, managed file and service together, and
forces review and recovery to account for a service that may carry the very
connection used to manage it. It advances the north star more directly than
expanding generic providers or fuzzing restoration alone. It is a selection,
not a claim that Helix currently supports or has deployed this workload.

## Source responsibility and intended scope

The source manifest selects these resources for the `nfs-master`, `nfs-disciple`
and `ssh-server` profiles. The package precedes the policy, which precedes the
service. The policy owns `/etc/ssh/sshd_config.d/00-workstation-password-login.conf`
with `PasswordAuthentication yes`, root ownership and mode `0644`. Its current
inspector checks the file and effective `sshd -T` output; application validates
the candidate and full configuration, then reloads SSH with a restart fallback.
The service declaration also names its expected executable and working directory.
The password-login setting is existing source intent, not a recommendation to
enable password authentication on other hosts.

The initial target is one explicitly selected Ubuntu workstation managed locally
by one controller, with APT, OpenSSH and a normally booted systemd. Pin the Ubuntu
release, package repository state and source revision in qualification before
claiming support. Preserve profile selection, dependency ordering, the existing
policy's effective behavior, and the source workflow's checks and failure
reporting. The workstation manifest and planner remain authoritative until a
deliberate integration transfers the complete responsibility; avoid two active
writers for these resources. Define the precise integration and ownership
handoff against that project's current source before implementing it.

Other workstation resources, arbitrary Ubuntu versions, other SSH policies,
remote rollout, fleet operation, concurrent controllers and secret management
are outside this first scope. Existing Debian container and Ubuntu facts
qualifications do not qualify this systemd workload. The
[booted systemd target](tests/README.md#booted-systemd-target) is the environment
for the evidence below; it qualifies service facts and the clean preview, first
apply, no-op rerun, file and service drift, stale review and missing authority of
the package, file and service chain. Invalid policy content is refused there before installation by
`sshd -t` on the staged fragment; validation of the combined installed configuration,
reload on change, partial failure and recovery remain open. No production machine is
selected or authorized for mutation by this document.

## Required evidence and unresolved boundaries

Before a cutover, establish a disposable, normally booted systemd environment
representative of the declared target and independently observe package version,
file bytes and metadata, effective SSH configuration, service state and actual
connectivity. Qualify clean preview, first application, second-run no-op,
independent drift of each resource, stale review, missing authority, invalid
configuration and partial failures. Confirm repairs touch only the resources
needed. Record exact versions and evidence, and retain a clear route back to the
existing workstation reconciliation.

Recovery must cover controller death around package, file and service mutations:
refuse blind replay of uncertain effects, independently observe the actual target,
reconcile the exact request where required, and produce a fresh review. Establish
what target identity and local coordination are needed, including the boundary
of any lock, before claiming safe recovery. A lock shared only by Helix does not
exclude the existing workstation executor or other administrators.

Changing SSH configuration can remove access. Prove that validation covers the
installed configuration and that failed activation is observable; qualify a
working out-of-band recovery path before any real-host rollout. The current
source's reload/restart fallback is not by itself evidence of uninterrupted
access or rollback. Decide how to handle package upgrades, service enablement,
pre-existing configuration and intervening external changes from observed
source behavior; do not silently infer these contracts. Do not store credentials
or private host inventory in repository evidence.

Completion requires the workstation's normal workflow to use Helix for this
chain, removal of its superseded Ansible execution path, independent acceptance
evidence and a documented migration and recovery procedure. Until then this is
an active migration choice, not a completed playbook replacement.
