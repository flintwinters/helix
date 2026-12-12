"""Docker daemon availability for suites that drive it, restoring a deliberate mask afterwards.

A workstation may mask docker.service to keep the daemon off. Test runs that need it unmask and
start it, then stop it and mask it again iff it was masked when the run began. The marker under
runtime/ records that obligation before the unmask, so a run killed before restoring hands it to
the next run instead of leaving the workstation silently unmasked.
"""
import contextlib
import os
import subprocess
import sys

UNIT = "docker.service"
UNITS = (UNIT, "docker.socket")
# Fixtures built on tests/suites/docker_nginx.py's Docker class; ssh_host reaches Docker only through
# tests/suites/ssh_docker.py behind HELIX_SSH_DOCKER=1.
SUITES = {"docker_nginx", "docker_linux", "ssh_nginx", "docker_facts", "docker_systemd"}


def needed(suites):
    """`suites` is the explicit selection, or None for the default (which excludes opt-in suites)."""
    selected = set(suites or ())
    return bool(selected & SUITES) or (
        os.environ.get("HELIX_SSH_DOCKER") == "1" and (suites is None or "ssh_host" in selected))


def _query(verb, unit):
    return subprocess.run(["systemctl", verb, unit], capture_output=True, text=True).stdout.strip()


def _sudo(*args):
    result = subprocess.run(["sudo", "-n", "systemctl", *args], capture_output=True, text=True)
    if result.returncode:
        raise RuntimeError(f"sudo -n systemctl {' '.join(args)} failed: {result.stderr.strip()}; "
                           "grant passwordless sudo for systemctl or unmask docker.service yourself")


@contextlib.contextmanager
def available(root, required):
    marker = root / "runtime" / "docker-daemon-masked"
    masked = required and (marker.exists() or _query("is-enabled", UNIT) == "masked")
    if not masked:
        yield
        return
    if not marker.exists():
        # Only units inactive before the unmask are stopped again; an inherited marker keeps its list.
        inactive = [unit for unit in UNITS if _query("is-active", unit) != "active"]
        marker.parent.mkdir(parents=True, exist_ok=True)
        marker.write_text(" ".join(inactive) + "\n")
    try:
        print(f"docker: unmasking {UNIT} for this run; it is remasked afterwards", file=sys.stderr)
        _sudo("unmask", UNIT)
        _sudo("start", UNIT)
        yield
    finally:
        # A marker inherited from a killed run lists the units that were inactive before it.
        stop = marker.read_text().split()
        if stop:
            _sudo("stop", *stop)
        _sudo("mask", UNIT)
        marker.unlink()
        print(f"docker: {UNIT} masked again", file=sys.stderr)
