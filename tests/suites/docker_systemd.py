"""Ubuntu 26.10 target whose systemd is PID 1, with service facts judged against systemctl itself."""
import time
from tests.suites.docker_facts import Fixture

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
        print(f'docker_systemd: local/SSH service facts matched systemctl on booted Ubuntu 26.10; {fixture.artifacts.relative_to(h.root)}')
    finally:
        if fixture.daemon_ready:
            fixture.cleanup()
