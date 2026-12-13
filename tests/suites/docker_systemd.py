"""Ubuntu 26.10 target whose systemd is PID 1, with service facts judged against systemctl itself."""
import json
import shutil
import subprocess
import time
from tests.suites.docker_facts import Fixture
from tests.suites.docker_nginx import controller_report

SYSTEMD_FLAGS = ('--cgroupns=private', '--security-opt', 'writable-cgroups=true',
                 '--tmpfs', '/run', '--tmpfs', '/run/lock', '--tmpfs', '/tmp')


class Systemd(Fixture):
    name = 'docker_systemd'
    run_flags = SYSTEMD_FLAGS

    def booted(self):
        # Until systemd's bus exists `systemctl` prints nothing; `degraded` is booted but not acceptable evidence.
        for _ in range(300):
            probe = self.exec('systemctl', 'is-system-running', check=False)
            if probe.stdout.strip() not in ('', 'initializing', 'starting'):
                break
            time.sleep(.2)
        assert probe.stdout.strip() == 'running', (probe.stdout, probe.stderr, self.exec('systemctl', '--failed', '--no-legend', check=False).stdout)

    def running_services(self):
        listing = self.exec('systemctl', '--no-pager', '--plain', '--no-legend', '--type=service', '--state=running', 'list-units').stdout
        return {line.split()[0] for line in listing.splitlines() if line.strip()}

HELPER = '/usr/local/bin/helix-linux-host'
PROGRAM = '/root/operate.yaml'
POLICY = '/etc/ssh/sshd_config.d/00-workstation-password-login.conf'
PACKAGE = 'package:apt:openssh-server'
FILE = 'file:' + POLICY


# The candidate fragment must pass sshd's own check before it replaces the live file. `sshd -t`
# refuses to run without /run/sshd, which systemd creates only while ssh.service runs
# (RuntimeDirectory=sshd), so the check creates it as the unit would.
SSHD_CHECK = ['/bin/sh', '-c', 'install -d -m 0755 /run/sshd && exec /usr/sbin/sshd -t -f "$1"', 'sshd-check', '%s']


def workstation(version, content='PasswordAuthentication yes\n'):
    """The ANSIBLE_MIGRATION.md workload: package, then policy, then service."""
    return {'packages': {'apt': {'openssh-server': {'version': version}}},
            'directories': {'/etc/ssh/sshd_config.d': {'after': [PACKAGE]}},
            'files': {POLICY: {'content': content, 'validate': SSHD_CHECK,
                               'after': [PACKAGE, 'directory:/etc/ssh/sshd_config.d']}},
            'services': {'ssh.service': {'active': True, 'enabled': True, 'after': [FILE]}}}


class Workload:
    """Helix drives std:linux inside the booted target; every verdict below comes from another observer."""

    def __init__(self, fixture):
        self.f = fixture
        fixture.command('cp', str(fixture.root / 'tests/fixtures/docker_linux/host.py'), fixture.container + ':' + HELPER)
        fixture.exec('chmod', '755', HELPER)
        fixture.command('cp', str(fixture.root / 'tests/programs/docker_linux/operate.yaml'), fixture.container + ':' + PROGRAM)
        self.version = fixture.exec('dpkg-query', '-W', '-f=${Version}', 'openssh-server').stdout

    def run(self, mode, config, review=None, *, grant=True):
        request = {'mode': mode, 'config': config, **({'before' if mode == 'plan' else 'review': review} if review is not None else {})}
        flags = ['--allow-command', HELPER] if grant else []
        result = self.f.command('exec', '-i', self.f.container, 'helix', 'perform', '--allow-stdin', '--allow-stdout', *flags,
                                '--command-timeout-ms', '300000', PROGRAM, input_text=json.dumps(request), timeout=330, check=False)
        return controller_report(result)

    def converge(self, config):
        review = self.run('check', config)
        return self.run('apply', config, review)

    def sh(self, script):
        return self.f.exec('sh', '-c', script, check=False)

    def package(self):
        return self.sh('dpkg-query -W -f=\'${db:Status-Status} ${Version}\' openssh-server').stdout

    def policy(self):
        # Bytes, owner and mode as the kernel reports them, not as the helper does.
        return self.sh(f'stat -c "%U:%G %a" {POLICY} && cat {POLICY}').stdout

    def sshd_password(self):
        return self.sh('sshd -T 2>/dev/null | grep -i ^passwordauthentication').stdout.strip().lower()

    def unit(self):
        active = self.sh('systemctl is-active ssh.service').stdout.strip()
        enabled = self.sh('systemctl is-enabled ssh.service').stdout.strip()
        return active, enabled

    def converged(self):
        assert self.package() == 'installed ' + self.version, self.package()
        assert self.policy() == 'root:root 644\nPasswordAuthentication yes\n', self.policy()
        assert self.sshd_password() == 'passwordauthentication yes', self.sshd_password()
        assert self.unit() == ('active', 'enabled'), self.unit()

    def purge(self):
        self.f.exec('sh', '-c', 'systemctl stop ssh.service ssh.socket; systemctl disable ssh.service ssh.socket; apt-get purge -y openssh-server; rm -rf /etc/ssh/sshd_config.d', check=False)
        assert self.package().split(' ')[0] != 'installed', self.package()

    def ssh_login(self):
        """A real client over the published port is the final observer of the service."""
        # Purging openssh-server discards host keys; the reinstalled server has a new identity to pin.
        hostkey = self.f.exec('cat', '/etc/ssh/ssh_host_ed25519_key.pub').stdout.split()
        self.f.known.write_text(f'[127.0.0.1]:{self.f.port} {hostkey[0]} {hostkey[1]}\n')
        probe = subprocess.run(['ssh', '-F', '/dev/null', '-o', 'BatchMode=yes', '-o', 'StrictHostKeyChecking=yes',
                                '-o', f'UserKnownHostsFile={self.f.known}', '-i', str(self.f.client), '-p', self.f.port,
                                'root@127.0.0.1', 'true'], capture_output=True, timeout=15)
        assert probe.returncode == 0, probe.stderr
        return True


def workload(fixture):
    w = Workload(fixture)
    config = workstation(w.version)
    w.purge()
    preview = w.run('plan', config, w.run('observe', config))
    assert preview['status'] == 'changed' and not preview.get('applied'), preview
    assert w.package().split(' ')[0] != 'installed', 'preview must not install'
    applied = w.converge(config)
    assert applied['status'] == 'changed' and applied.get('applied'), applied
    w.converged()
    assert w.ssh_login(), 'sshd must accept the harness key after Helix installed and started it'
    actions = fixture.exec('cat', '/var/lib/helix-linux-host/actions.jsonl').stdout
    rerun = w.converge(config)
    assert rerun['status'] == 'unchanged', rerun
    assert fixture.exec('cat', '/var/lib/helix-linux-host/actions.jsonl').stdout == actions, 'no-op rerun performed a mutation'
    # Drift: the policy file flips; sshd -T must disagree first, and Helix must restore only the file.
    w.sh(f'printf "PasswordAuthentication no\\n" > {POLICY} && systemctl reload ssh.service')
    assert w.sshd_password() == 'passwordauthentication no', 'drift injection did not change sshd'
    before = fixture.exec('cat', '/var/lib/helix-linux-host/actions.jsonl').stdout.splitlines()
    repaired = w.converge(config)
    assert repaired['status'] == 'changed', repaired
    w.sh('systemctl reload ssh.service')
    w.converged()
    touched = [json.loads(row) for row in fixture.exec('cat', '/var/lib/helix-linux-host/actions.jsonl').stdout.splitlines()[len(before):]]
    assert [row.get('resource') for row in touched] == [FILE], touched
    # Service drift: stopped and disabled.
    w.sh('systemctl disable --now ssh.service ssh.socket')
    assert w.unit() == ('inactive', 'disabled'), w.unit()
    w.converge(config)
    w.converged()
    # A review for yesterday's desired state is not authority for a changed one.
    stale = w.run('check', config)
    changed = workstation(w.version, 'PasswordAuthentication no\n')
    refused = w.run('apply', changed, stale)
    assert refused['status'] == 'failed' and refused['applied'] is False, refused
    w.converged()
    # Authority comes from the caller's grants.
    denied = w.run('check', config, grant=False)
    assert denied['status'] == 'failed' and denied.get('error'), denied
    w.converged()
    invalid_configuration(w)


def invalid_configuration(w):
    """Policy content sshd rejects must never become installed configuration (ANSIBLE_MIGRATION.md).

    The source workflow validates candidate and full configuration before activation. Without that,
    the broken file sits dormant: the running sshd keeps its old config, and the next restart or
    reboot removes access. So the decisive observers are `sshd -t` on the installed tree and a
    real login after a restart, judged before the Helix report."""
    broken = workstation(w.version, 'PasswordAuthentication maybe\n')
    result = w.converge(broken)
    validity = w.sh('sshd -t')
    assert validity.returncode == 0, ('Helix installed configuration sshd rejects', validity.stderr.strip(), w.policy(), result)
    w.sh('systemctl restart ssh.service')
    assert w.ssh_login(), 'sshd must still accept logins after a restart following a refused invalid policy'
    assert result['status'] == 'failed' and result['applied'] is False, result
    w.converged()


def verify(h):
    fixture = Systemd(h)
    try:
        fixture.provision()
        metadata = fixture.command('inspect', fixture.container).stdout
        assert '"Privileged": false' in metadata and '"CapAdd": null' in metadata, 'systemd target must stay unprivileged'
        for remote in (False, True):
            snapshot = fixture.gather(remote, select=['service_manager', 'services'])
            facts = snapshot['facts']
            assert facts['service_manager']['status'] == 'known' and facts['service_manager']['value'] == 'systemd', facts['service_manager']
            assert facts['services']['status'] == 'known', facts['services']
            # Remote access socket-activates ssh.service, so observe the independent listing after the Helix one.
            observed = {row['unit'] for row in facts['services']['value']}
            expected = fixture.running_services()
            assert observed == expected, (sorted(observed ^ expected), remote)
            assert 'ssh.service' in expected or not remote, expected
        fixture.fresh()
        workload(fixture)
        print(f'docker_systemd: local/SSH service facts matched systemctl and the OpenSSH workload converged on booted Ubuntu 26.10; {fixture.artifacts.relative_to(h.root)}')
    finally:
        if fixture.daemon_ready:
            fixture.cleanup()
