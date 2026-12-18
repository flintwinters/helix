# Workstation OpenSSH migration

The selected proving workload is the `openssh-server`, `password-login` and
`ssh.service` dependency chain in the workstation setup manifest, at source
revision `8e5aa5d8a9209c013f73361667bb73b40dc268c1`. That project generates
short-lived Ansible plays from its manifest and planner; there is no standalone
playbook to copy. The target is to replace Ansible execution for this chain in
the ordinary workstation reconciliation workflow, not to substitute a fixture
for it or retire the rest of the workstation's Ansible backend. Recheck the
upstream revision and its contracts before implementing a cutover.

The chain exercises a real package, managed file and service together, and
forces review and recovery to account for a service that may carry the very
connection used to manage it. This is a selection, not a claim that Helix
supports or has deployed this workload. The ordered steps to completion are the
charter's [completion path](CHARTER.md#workstation-openssh-completion-path); this
document owns the target, scope, current evidence and the boundaries those steps
must respect.

## Source contract and scope

The source manifest selects these resources for the `nfs-master`, `nfs-disciple`
and `ssh-server` profiles. The package precedes the policy, which precedes the
service. The policy owns `/etc/ssh/sshd_config.d/00-workstation-password-login.conf`
with `PasswordAuthentication yes`, root ownership and mode `0644`. Its inspector
checks the file and effective `sshd -T` output; application validates the
candidate and full configuration, then reloads SSH with a restart fallback. The
service declaration also names its expected executable and working directory.
The password-login setting is existing source intent, not a recommendation for
other hosts.

The initial target is one explicitly selected Ubuntu workstation managed locally
by one controller, with APT, OpenSSH and a normally booted systemd. Preserve
profile selection, dependency ordering, the policy's effective behavior and the
source workflow's checks and failure reporting. The workstation manifest and
planner stay authoritative until a deliberate integration transfers the complete
responsibility; never run two active writers for these resources.

Out of scope: other workstation resources, other Ubuntu versions or SSH
policies, remote rollout, fleets, concurrent controllers and secret management.
No production machine is selected or authorized for mutation by this document.

## Current evidence

The [booted systemd target](tests/README.md#booted-systemd-target) (Ubuntu
26.10, `docker_systemd`) qualifies service facts and, for the package, file and
service chain: clean preview, first apply, no-op rerun, file and service drift
repair, stale review, missing authority, and refusal of invalid policy content by
`sshd -t` on the staged fragment. Open: validation of the combined installed
configuration, reload on change, partial failure and controller-death recovery.
Debian container and Ubuntu facts qualifications do not qualify this workload.

## Boundaries

- A lock shared only by Helix does not exclude the workstation executor or other
  administrators; define target identity and coordination before claiming safe
  recovery.
- Changing SSH configuration can remove access. The source's reload/restart
  fallback is not evidence of uninterrupted access or rollback; qualify a working
  out-of-band recovery route before any real-host mutation.
- Decide package upgrades, service enablement, pre-existing configuration and
  intervening external changes from observed source behavior, never by inference.
- Keep credentials and private host inventory out of repository evidence.
