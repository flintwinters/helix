"""Derived and promise-enforced dependency classes of saved machines (charter section 2).

Closed: the pure import workload finishes elsewhere from its checkpoint alone. Bound: a journaled
workload is interrupted, moved and finished with fresh grants in another directory. Open: a
computed operation stays open unless a promise bounds it, and the promise refuses the rest.
"""
import json
import os
from pathlib import Path
import shutil
import signal
import subprocess
import tempfile
import time

import yaml

BOUND_PROGRAM = """!call
- let
- seen: !call [effect, stdin, null]
  text: !call [effect, file_read, input.txt]
  name: !call [effect, env, HELIX_DEPENDENCY_NAME]
- !call [effect, file_write, {path: output.txt, text: !call [concat, !ref seen, !ref text, !ref name]}]
"""
BOUND_OPERATIONS = ['env', 'file_read', 'file_write', 'stdin']


def report(h, path, cwd=None):
    result = h.helix('dependencies', str(path), cwd=cwd)
    assert result.returncode == 0, result
    data = yaml.safe_load(result.stdout)
    assert data['format'] == 'helix.dependencies.v1', data
    return data


def saved(h, base, name, source, *options):
    (base / f'{name}.yaml').write_text(source)
    result = h.helix('snapshot', str(base / f'{name}.yaml'), *options)
    assert result.returncode == 0, result
    (base / f'{name}.snapshot').write_text(result.stdout)
    return base / f'{name}.snapshot'


def closed(h, base):
    (base / 'helper.yaml').write_text('value: 42\n')
    source = 'helper: !call [import, "helper.yaml"]\nanswer: !ref helper.value\n'
    derived = report(h, saved(h, base, 'derived', source, '--steps', '3'))
    assert (derived['class'], derived['enforced'], derived['operations']) == ('closed', False, []), derived
    checkpoint = saved(h, base, 'closed', source, '--steps', '3', '--effects', '')
    (base / 'helper.yaml').unlink()
    destination = base / 'elsewhere'
    destination.mkdir()
    moved = destination / 'machine.snapshot'
    shutil.move(str(checkpoint), moved)
    data = report(h, moved, cwd=destination)
    assert (data['class'], data['enforced'], data['permitted']) == ('closed', True, []), data
    assert data['captured']['programs'] >= 1 and data['pending_effect'] is None, data
    restored = h.helix('restore', str(moved), cwd=destination)
    assert restored.returncode == 0 and yaml.safe_load(restored.stdout)['root']['answer'] == 42, restored


def open_and_refused(h, base):
    computed = 'op: command\nresult: !call [effect, !ref op, {program: /bin/true, args: []}]\n'
    data = report(h, saved(h, base, 'open', computed))
    assert data['class'] == 'open' and not data['enforced'], data
    assert [(row['operation'], row['boundary']) for row in data['operations']] == [(None, 'open')], data
    # The promise bounds the computed name; the requested `command` is refused before dispatch.
    bounded = saved(h, base, 'bounded', computed, '--effects', 'file_read')
    data = report(h, bounded)
    assert (data['class'], data['enforced']) == ('bound', True), data
    assert [row['operation'] for row in data['operations']] == ['file_read'], data
    refused = h.helix('restore', str(bounded))
    state = yaml.safe_load(refused.stdout)
    assert refused.returncode == 1 and state['error']['kind'] == 'promise', refused
    literal = 'a: !call [effect, env, HOME]\nb: !call [effect, file_read, x]\n'
    data = report(h, saved(h, base, 'refused', literal, '--effects', 'file_read'))
    assert data['refused'] == {'env': 1} and data['class'] == 'bound', data
    malformed = base / 'malformed.snapshot'
    malformed.write_text('format: helix-execution\n')
    failed = h.helix('dependencies', str(malformed))
    assert failed.returncode == 1 and yaml.safe_load(failed.stdout)['errors'][0]['kind'] == 'dependencies', failed


def bound(h, base):
    origin, destination = base / 'origin', base / 'destination'
    origin.mkdir(), destination.mkdir()
    source = origin / 'program.yaml'
    source.write_text(BOUND_PROGRAM)
    journal = origin / 'journal.json'
    process = subprocess.Popen(
        [str(h.binary), 'perform', '--effects', ','.join(BOUND_OPERATIONS), '--allow-stdin',
         '--checkpoint', str(journal), str(source)],
        cwd=origin, stdin=subprocess.PIPE, stdout=subprocess.PIPE, stderr=subprocess.PIPE,
        text=True, start_new_session=True)
    try:
        deadline = time.monotonic() + 20
        while True:
            assert process.poll() is None, process.communicate()
            assert time.monotonic() < deadline, 'controller never dispatched stdin'
            try:
                if json.loads(journal.read_text())['phase'] == 'in_flight':
                    break
            except (FileNotFoundError, json.JSONDecodeError):
                pass
            time.sleep(0.02)
    finally:
        os.killpg(process.pid, signal.SIGKILL)
        process.communicate(timeout=10)
    # The test supplied no stdin, so it observed the outcome independently: nothing was read.
    observed = origin / 'observed.json'
    observed.write_text(json.dumps({'request': {'id': 1, 'operation': 'stdin', 'payload': None},
                                    'outcome': {'ok': 'seen-'}}))
    assert h.helix('reconcile', str(journal), str(observed)).returncode == 0
    shutil.rmtree(destination)
    shutil.copytree(origin, destination)
    shutil.rmtree(origin)
    moved = destination / 'journal.json'
    data = report(h, moved, cwd=destination)
    assert (data['class'], data['enforced'], data['permitted']) == ('bound', True, BOUND_OPERATIONS), data
    assert sorted(row['operation'] for row in data['operations']) == BOUND_OPERATIONS, data
    assert data['captured']['completed_effects'] == 1, data
    # Binding is the destination's job: without the read grant the copy fails, never succeeds.
    (destination / 'input.txt').write_text('text-')
    branch = destination / 'ungranted.json'
    shutil.copy(moved, branch)
    denied = h.helix('perform', '--resume-checkpoint', str(branch), cwd=destination)
    assert denied.returncode != 0 and 'capability' in denied.stderr, denied
    env = {**os.environ, 'HELIX_DEPENDENCY_NAME': 'name'}
    resumed = subprocess.run(
        [str(h.binary), 'perform', '--allow-read', str(destination), '--allow-write', str(destination),
         '--allow-env', 'HELIX_DEPENDENCY_NAME', '--resume-checkpoint', str(moved)],
        cwd=destination, env=env, capture_output=True, text=True, timeout=h.timeout)
    assert resumed.returncode == 0, resumed
    assert (destination / 'output.txt').read_text() == 'seen-text-name'


def verify(h):
    with tempfile.TemporaryDirectory(dir=h.root / 'runtime', prefix='dependency-closure-') as directory:
        base = Path(directory)
        for case in (closed, open_and_refused, bound):
            case_dir = base / case.__name__
            case_dir.mkdir()
            case(h, case_dir)
