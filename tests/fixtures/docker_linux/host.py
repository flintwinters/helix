#!/usr/bin/env python3
"""Narrow Debian mechanisms invoked through Helix's authorized command effect.

One operation per invocation (`OP JSON`, or `OP -` with JSON on stdin): `observe` reports the actual state of named resources and
`apply` makes exactly one resource match a value Helix already chose (`null` removes it).
This executable never plans, orders, retries, or decides what should exist. Fault controls
belong to the test fixture; they are not provider input.
"""
import grp
import json
import os
from pathlib import Path
import pwd
import stat
import subprocess
import sys
import tempfile
import time
import uuid

DATA = Path('/var/lib/helix-linux-host')
RUN = Path('/run/helix-linux')
# Managed paths are limited to these fixture roots; anything else is refused before any effect.
ROOTS = tuple(Path(root) for root in ('/etc/helix-demo', '/srv/helix', '/home', '/opt/helix-demo', '/var/lib/helix-demo',
                                      '/etc/ssh/sshd_config.d'))
LIMIT = 1048576


def event(**details):
    """Completed mutations are fixture evidence, never a planning input."""
    DATA.mkdir(parents=True, exist_ok=True)
    with (DATA / 'actions.jsonl').open('a') as stream:
        stream.write(json.dumps({'phase': 'completed', **details}, sort_keys=True) + '\n')


def fault(resource):
    path = RUN / 'fault.json'
    return json.loads(path.read_text()).get(resource) if path.exists() else None


def pause(resource, phase):
    (RUN / 'fault-reached.json').write_text(json.dumps({'resource': resource, 'phase': phase, 'pid': os.getpid()}))
    deadline = time.monotonic() + 120
    while not (RUN / 'fault-release').exists():
        if time.monotonic() >= deadline:
            raise TimeoutError('fixture pause exceeded 120 seconds')
        time.sleep(0.05)


def command(arguments, timeout=60):
    # Package tools are children of this helper, so their captured output must
    # be bounded too; the outer effect host only sees the final framed reply.
    RUN.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryFile(dir=RUN) as stdout, tempfile.TemporaryFile(dir=RUN) as stderr:
        child = subprocess.Popen(arguments, stdout=stdout, stderr=stderr,
                                 env={**os.environ, 'DEBIAN_FRONTEND': 'noninteractive'})
        try:
            deadline = time.monotonic() + timeout
            while child.poll() is None:
                if max(os.fstat(stdout.fileno()).st_size, os.fstat(stderr.fileno()).st_size) > LIMIT:
                    raise RuntimeError('mechanism command exceeded its output limit')
                if time.monotonic() >= deadline:
                    raise subprocess.TimeoutExpired(arguments, timeout)
                time.sleep(0.02)
            stdout.seek(0)
            stderr.seek(0)
            output, error = stdout.read(LIMIT + 1), stderr.read(LIMIT + 1)
            if max(len(output), len(error)) > LIMIT:
                raise RuntimeError('mechanism command exceeded its output limit')
            if child.returncode:
                raise RuntimeError(json.dumps({'command': arguments[0], 'code': child.returncode,
                                               'stderr': error[-8192:].decode(errors='replace'),
                                               'stdout': output[-8192:].decode(errors='replace')}))
            return output.decode('utf-8')
        finally:
            if child.poll() is None:
                child.kill()
                child.wait(timeout=2)


def target():
    DATA.mkdir(parents=True, exist_ok=True)
    path = DATA / 'target-id'
    if not path.exists():
        descriptor, staging = tempfile.mkstemp(prefix='.identity-', dir=DATA)
        try:
            with os.fdopen(descriptor, 'w') as stream:
                stream.write(uuid.uuid4().hex)
                stream.flush()
                os.fsync(stream.fileno())
            try:
                # Publish one complete identity, without replacing a concurrent
                # observer's winner or exposing a partially written identifier.
                os.link(staging, path)
                fsync_directory(DATA)
            except FileExistsError:
                pass
        finally:
            Path(staging).unlink(missing_ok=True)
    return path.read_text()


def managed(name):
    path = Path(name)
    if not path.is_absolute() or '..' in path.parts or not any(root == path or root in path.parents for root in ROOTS):
        raise ValueError('path outside owned fixture roots: ' + name)
    for ancestor in path.parents:
        if ancestor.is_symlink():
            raise ValueError('symlink in managed path: ' + name)
    return path


def owner_name(uid):
    try:
        return pwd.getpwuid(uid).pw_name
    except KeyError:
        return str(uid)


def group_name(gid):
    try:
        return grp.getgrgid(gid).gr_name
    except KeyError:
        return str(gid)


def uid_of(name):
    try:
        return pwd.getpwnam(name).pw_uid
    except KeyError:
        raise ValueError('unknown owner: ' + name) from None


def gid_of(name):
    try:
        return grp.getgrnam(name).gr_gid
    except KeyError:
        raise ValueError('unknown group: ' + name) from None


def observe_group(name):
    try:
        return {'gid': grp.getgrnam(name).gr_gid}
    except KeyError:
        return None


def observe_user(name):
    try:
        entry = pwd.getpwnam(name)
    except KeyError:
        return None
    return {'uid': entry.pw_uid, 'group': group_name(entry.pw_gid), 'home': entry.pw_dir, 'shell': entry.pw_shell}


def observe_apt(name):
    query = subprocess.run(['dpkg-query', '-W', '-f=${db:Status-Status} ${Version}', name],
                           capture_output=True, text=True, timeout=10)
    if query.returncode not in (0, 1):
        raise RuntimeError('package observation failed: ' + query.stderr)
    if query.returncode == 1 and 'no packages found matching' not in query.stderr:
        raise RuntimeError('unknown package state: ' + query.stderr)
    status, _, version = query.stdout.partition(' ')
    if query.returncode == 0 and status not in ('installed', 'not-installed', 'config-files'):
        raise RuntimeError('incomplete or unknown package state: ' + query.stdout)
    return {'version': version} if query.returncode == 0 and status == 'installed' else None


def package_operation(operation):
    """Dispatch a `MANAGER:NAME` key to that manager's mechanism; Helix types each manager's names and versions."""
    def run(key, *value):
        manager, _, name = key.partition(':')
        if manager not in PACKAGE_MANAGERS:
            raise ValueError('unsupported package manager: ' + manager)
        return PACKAGE_MANAGERS[manager][operation](name, *value)
    return run


def metadata(info):
    return {'owner': owner_name(info.st_uid), 'group': group_name(info.st_gid), 'mode': stat.S_IMODE(info.st_mode)}


def observe_directory(name):
    try:
        info = managed(name).lstat()
    except FileNotFoundError:
        return None
    if not stat.S_ISDIR(info.st_mode):
        raise ValueError('managed path is not a directory: ' + name)
    return metadata(info)


def observe_file(name):
    path = managed(name)
    try:
        info = path.lstat()
    except FileNotFoundError:
        return None
    if not stat.S_ISREG(info.st_mode):
        raise ValueError('managed path is not a regular file: ' + name)
    if info.st_size > LIMIT:
        raise ValueError('managed file exceeds fixture limit: ' + name)
    # Universal-newline text reads would silently equate CRLF/CR with LF.
    return {'content': path.read_bytes().decode('utf-8'), **metadata(info)}


def observe_symlink(name):
    path = managed(name)
    if not path.is_symlink():
        if path.exists():
            raise ValueError('managed path is not a symlink: ' + name)
        return None
    return {'target': os.readlink(path)}


def systemctl(*arguments):
    return subprocess.run(['systemctl', '--no-pager', *arguments], capture_output=True, text=True, timeout=30)


def observe_service(name):
    load = systemctl('show', '--property=LoadState', '--value', name)
    if load.returncode:
        raise RuntimeError('service observation failed: ' + load.stderr)
    if load.stdout.strip() == 'not-found':
        return None
    # is-active/is-enabled exit nonzero for inactive/disabled; only their words are the state.
    return {'active': systemctl('is-active', name).stdout.strip() == 'active',
            'enabled': systemctl('is-enabled', name).stdout.strip() == 'enabled'}


OBSERVERS = {'group': observe_group, 'user': observe_user, 'package': package_operation('observe'),
             'directory': observe_directory, 'file': observe_file, 'service': observe_service,
             'symlink': observe_symlink}


def observe(payload):
    mode = fault('observe')
    if mode == 'fail':
        raise RuntimeError('injected observation failure')
    subjects = payload['subjects']
    if set(subjects) - set(OBSERVERS):
        raise ValueError('unsupported resource kind')
    result = {'target': target(),
              'resources': {f'{kind}:{key}': OBSERVERS[kind](key) for kind, keys in subjects.items() for key in keys}}
    if mode == 'missing' and result['resources']:
        result['resources'].pop(next(iter(result['resources'])))
    if mode == 'extra':
        result['resources']['file:/not-declared'] = None
    if mode == 'invalid-value' and result['resources']:
        result['resources'][next(iter(result['resources']))] = 42
    return result


def apply_group(name, value):
    if value is None:
        # A group independently removed after observation is already absent.
        if observe_group(name) is not None:
            command(['groupdel', name])
    elif observe_group(name) is None:
        command(['groupadd', '-g', str(value['gid']), name])
    else:
        command(['groupmod', '-g', str(value['gid']), name])


def apply_user(name, value):
    if value is None:
        # Shadow's default USERGROUPS_ENAB=yes couples userdel to deletion of
        # an independently managed (or omitted) same-named group. Bootstrap owns
        # this prerequisite; refuse an ambiguous/unsafe policy before mutation.
        definitions = [line.partition('#')[0].split() for line in Path('/etc/login.defs').read_text().splitlines()]
        settings = [fields for fields in definitions if fields and fields[0] == 'USERGROUPS_ENAB']
        if settings != [['USERGROUPS_ENAB', 'no']]:
            raise ValueError('user deletion requires exactly one USERGROUPS_ENAB no setting to preserve group resources')
        command(['userdel', name])
        return
    # The home directory is its own declared resource; account creation never makes one.
    flags = ['-u', str(value['uid']), '-g', value['group'], '-d', value['home'], '-s', value['shell']]
    command(['usermod' if observe_user(name) else 'useradd', *([] if observe_user(name) else ['-M']), *flags, name])


def apply_apt(name, value):
    arguments = ['apt-get', '-y', '--no-install-recommends', '-o', 'DPkg::Lock::Timeout=3']
    if fault(f'package:apt:{name}') == 'repository':
        arguments += ['-o', 'Acquire::http::Proxy=http://127.0.0.1:1', '-o', 'Acquire::Retries=0']
    if value is None:
        command([*arguments, 'remove', name], timeout=120)
    else:
        command([*arguments, 'install', '--allow-downgrades', f"{name}={value['version']}"], timeout=300)


PACKAGE_MANAGERS = {'apt': {'observe': observe_apt, 'apply': apply_apt}}


def apply_directory(name, value):
    path = managed(name)
    if value is None:
        observe_directory(name)
        path.rmdir()
        return
    if observe_directory(name) is None:
        os.mkdir(path)
    os.chown(path, uid_of(value['owner']), gid_of(value['group']))
    os.chmod(path, value['mode'])


def fsync_directory(path):
    descriptor = os.open(path, os.O_RDONLY | os.O_DIRECTORY)
    try:
        os.fsync(descriptor)
    finally:
        os.close(descriptor)


def apply_file(name, value, validate=()):
    path = managed(name)
    observe_file(name)
    if value is None:
        path.unlink(missing_ok=True)
        fsync_directory(path.parent)
        return
    content = value['content'].encode('utf-8')
    if len(content) > LIMIT:
        raise ValueError('managed file exceeds fixture limit: ' + name)
    descriptor, staging = tempfile.mkstemp(prefix='.helix-', dir=path.parent)
    try:
        with os.fdopen(descriptor, 'wb') as stream:
            stream.write(content)
            os.fchown(stream.fileno(), uid_of(value['owner']), gid_of(value['group']))
            os.fchmod(stream.fileno(), value['mode'])
            stream.flush()
            os.fsync(stream.fileno())
        if validate:
            # The staged bytes, owner and mode are exactly what os.replace would install.
            if '%s' not in validate:
                raise ValueError('validate must pass the candidate as an argument exactly "%s"')
            command([staging if argument == '%s' else argument for argument in validate], timeout=60)
        if fault(f'file:{name}') == 'replace-failure':
            raise OSError('injected file replacement failure')
        os.replace(staging, path)
        if fault(f'file:{name}') == 'after-replace':
            raise OSError('injected failure after file replacement')
        fsync_directory(path.parent)
    finally:
        Path(staging).unlink(missing_ok=True)


def apply_symlink(name, value):
    path = managed(name)
    observe_symlink(name)
    if value is None:
        path.unlink(missing_ok=True)
        fsync_directory(path.parent)
        return
    staging = path.parent / f'.helix-{uuid.uuid4().hex}'
    try:
        os.symlink(value['target'], staging)
        os.replace(staging, path)
        fsync_directory(path.parent)
    finally:
        if staging.is_symlink():
            staging.unlink()


def apply_service(name, value):
    if value is None:
        raise ValueError(f'service {name} cannot be removed; declare active: false and enabled: false instead')
    if observe_service(name) is None:
        raise ValueError(f'service {name} is not installed; declare its package first')
    # Boot-time state first so a failed start still leaves the requested enablement.
    command(['systemctl', 'enable' if value['enabled'] else 'disable', name], timeout=60)
    command(['systemctl', 'start' if value['active'] else 'stop', name], timeout=60)


APPLIERS = {'group': apply_group, 'user': apply_user, 'package': package_operation('apply'),
            'directory': apply_directory, 'file': apply_file, 'service': apply_service,
            'symlink': apply_symlink}


def apply(payload):
    kind, key, value = payload['kind'], payload['key'], payload['value']
    if kind not in APPLIERS or not isinstance(key, str) or not (value is None or isinstance(value, dict)):
        raise ValueError('invalid apply request')
    resource = f'{kind}:{key}'
    mode = fault(resource)
    if mode == 'fail':
        raise RuntimeError('injected ' + resource + ' failure')
    if mode == 'false-success':
        return {'completed': True, 'fixture_false_success': True}
    if mode == 'delay':
        pause(resource, 'before')
    validate = payload.get('validate') or []
    if not (isinstance(validate, list) and all(isinstance(argument, str) for argument in validate)) or (validate and kind != 'file'):
        raise ValueError('invalid validate command')
    APPLIERS[kind](key, value, validate) if validate else APPLIERS[kind](key, value)
    event(operation='apply', resource=resource, action='remove' if value is None else 'set')
    if mode == 'after-mutation':
        pause(resource, 'after')
    if mode == 'after-failure':
        raise RuntimeError('injected failure after mutation: ' + resource)
    return {'completed': True, 'resource': resource}


def main():
    payload = None
    try:
        if len(sys.argv) != 3:
            raise ValueError('usage: helix-linux-host OP JSON')
        encoded = sys.argv[2]
        if encoded == '-':
            encoded = sys.stdin.buffer.read(8 * LIMIT + 1)
            if len(encoded) > 8 * LIMIT:
                raise ValueError('helper request exceeds fixture limit')
        payload = json.loads(encoded)
        if not isinstance(payload, dict):
            raise ValueError('payload must be an object')
        operations = {'observe': observe, 'apply': apply}
        if sys.argv[1] not in operations:
            raise ValueError('unsupported host operation: ' + sys.argv[1])
        if sys.argv[1] == 'observe':
            mode = fault('observe')
            if mode in ('malformed', 'error-malformed', 'error-scalar'):
                print('{"error":42}' if mode == 'error-scalar' else '{not json')
                return 0 if mode == 'malformed' else 1
        print(json.dumps(operations[sys.argv[1]](payload), sort_keys=True))
    except (OSError, ValueError, KeyError, RuntimeError, subprocess.SubprocessError) as error:
        details = {'kind': type(error).__name__, 'message': str(error)}
        if len(sys.argv) > 1 and sys.argv[1] == 'apply' and isinstance(payload, dict):
            # A nonzero reply acknowledges failure, not absence of side effects.
            details['resource'] = f"{payload.get('kind')}:{payload.get('key')}"
            details['mutation_may_have_occurred'] = True
        print(json.dumps({'error': details}, sort_keys=True))
        return 1
    return 0


if __name__ == '__main__':
    raise SystemExit(main())
