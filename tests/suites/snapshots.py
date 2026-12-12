"""Disk restoration in fresh CLI processes; independent expected values and damaged states."""
import copy
import difflib
import json
import re
import tempfile
from pathlib import Path

import yaml

# Pure regions and lowered calls off: every node visit is a transition boundary.
STEPWISE = {'HELIX_NO_FAST': '1'}


def verify(h):
    def invoke(command, source, *args, env=None):
        # Restoration reproduces annotations, so the run oracle must retain them too.
        flags = ['--annotations'] if command == 'run' else []
        result = h.helix(command, *flags, '-', *args, stdin=source, env=env)
        assert result.returncode in (0, 1), (command, result)
        assert not result.stderr, (command, result.stderr)
        return result, yaml.load(result.stdout, Loader=getattr(yaml, 'CSafeLoader', yaml.SafeLoader))


    # The two invocations own separate caches. A nested callback reads each
    # activation's first successful result without forcing the unused binding.
    shared = """
solve: !call
  - fn
  - [x]
  - !call
      - let
      - {shared: !call [add, !ref x, 1], unused: !call [div, 1, 0]}
      - !call [map, !call [fn, [x], !call [add, !ref shared, !ref x]], [0, 1, 2]]
result: [!call [solve, 10], !call [solve, 20]]
"""
    _, unbroken = invoke('run', shared)
    assert unbroken['root']['result'] == [[11, 12, 13], [21, 22, 23]]
    saw_pending = saw_cached = False
    for steps in range(200):
        result, snapshot = invoke('snapshot', shared, '--steps', str(steps))
        requests = [request for row in snapshot['objects'].values() if row['kind'] == 'evaluator'
                    for request in row['value']['requests']]
        pending = any(row['kind'] == 'ShareBinding' for row in requests)
        cached = any(row['kind'] == 'SharedBodyEnd' and row['bindings'] for row in requests)
        if (pending and not saw_pending) or (cached and not saw_cached):
            canonical, _ = invoke('restore', result.stdout, '--steps', '0')
            assert canonical.stdout == result.stdout
            _, restored = invoke('restore', result.stdout)
            assert restored == unbroken, (steps, restored)
            saw_pending |= pending
            saw_cached |= cached
        if saw_pending and saw_cached:
            break
    assert saw_pending and saw_cached

    with tempfile.TemporaryDirectory(dir=h.root / 'runtime', prefix='shared-binding-') as directory:
        source = Path(directory) / 'effects.yaml'
        source.write_text("""
run: !call
  - fn
  - []
  - !call
      - let
      - {write: !call [effect, stdout, x]}
      - !call [map, !call [fn, [unused], !ref write], [1, 2]]
result: !call [run]
""")
        performed = h.helix('perform', '--allow-stdout', str(source))
        assert performed.returncode == 0 and performed.stdout == 'xx', performed

    program = {'!call': ['let', {'f': {'!call': ['fn', [['x', 'integer']],
        {'!call': ['add', {'!ref': 'x'}, 3]}, 'integer']}}, {'!call': ['f', 7]}]}
    text = json.dumps(program)
    _, expected = invoke('run', text)
    found_local = False
    snapshots = []
    for steps in range(0, 80, 2):
        result, saved = invoke('snapshot', text, '--steps', str(steps))
        snapshots.append(saved)
        # A fresh process must preserve the canonical document when no transition
        # occurs: allocator identities must not leak into reviewable state diffs.
        canonical, unchanged = invoke('restore', result.stdout, '--steps', '0')
        assert unchanged == saved, ('zero-step snapshot changed', steps)
        assert canonical.stdout == result.stdout, ('snapshot spelling changed', steps)
        restored, state = invoke('restore', result.stdout)
        assert restored.returncode == 0 and state == expected, (steps, state)
        for row in saved['objects'].values():
            if row['kind'] != 'evaluator':
                continue
            e = row['value']
            # An active parameter frame supplies the next lexical read. Changing it
            # should change the result without re-running its caller or its source.
            if (e['environment'] and e['requests'] and e['requests'][-1]['kind'] == 'Eval'
                    and e['environment'][-1]['args'] == [{'integer': 7}]):
                changed = copy.deepcopy(saved)
                for candidate in changed['objects'].values():
                    if candidate['kind'] == 'evaluator' and candidate['value']['environment']:
                        candidate['value']['environment'][-1]['args'] = [{'integer': 11}]
                _, branch = invoke('restore', json.dumps(changed))
                if branch.get('root') == 14:
                    canonical_branch, _ = invoke('restore', json.dumps(changed), '--steps', '0')
                    delta = list(difflib.unified_diff(result.stdout.splitlines(),
                        canonical_branch.stdout.splitlines()))
                    removed = [line[1:] for line in delta if line.startswith('-') and not line.startswith('---')]
                    added = [line[1:] for line in delta if line.startswith('+') and not line.startswith('+++')]
                    assert removed and len(removed) == len(added), delta
                    assert all(old.replace('7', '11') == new for old, new in zip(removed, added)), delta
                    found_local = True
        if saved['objects'][saved['machine']]['value']['status'] == 'finished':
            break
    assert found_local, 'no editable live parameter boundary exercised'

    # A substantial nested-call workload exposes progress and locals directly in
    # the checkpoint. Independent arithmetic checks guard against two executions
    # agreeing on the same wrong answer. The default engine completes these pure
    # calls in one transition (LANGUAGE.md, transition boundaries), so the
    # checkpoints come from the stepwise transition function; the default engine
    # must resume them and reach the uninterrupted result.
    workload = {'!call': ['let', {
        'inner': {'!call': ['fn', ['x'], {'!call': ['mul', {'!ref': 'x'}, 2]}]},
        'outer': {'!call': ['fn', ['n'], {'!call': ['inner', {'!ref': 'n'}]}]},
    }, {'!call': ['map', {'!ref': 'outer'}, list(range(120))]}]}
    workload_text = json.dumps(workload)
    _, uninterrupted = invoke('run', workload_text)
    assert uninterrupted == {'status': 'finished', 'root': [2 * n for n in range(120)]}, uninterrupted
    nested_boundary = False
    observed = []
    for steps in range(400, 440):
        checkpoint, saved = invoke('snapshot', workload_text, '--steps', str(steps), env=STEPWISE)
        evaluators = [row['value'] for row in saved['objects'].values() if row['kind'] == 'evaluator']
        iterations = [request['iteration'] for evaluator in evaluators
                      for request in evaluator['requests'] if request['kind'] == 'Iterated']
        observed.append((steps, [[r['kind'] for r in e['requests']] for e in evaluators]))
        if not iterations or not any(
                sum(request['kind'] == 'CallEnd' for request in e['requests']) >= 2
                and any(frame['args'] for frame in e['environment']) for e in evaluators):
            continue
        progress = iterations[0]
        assert 0 < len(progress['output']) < 120, progress
        assert progress['output'] == [{'integer': 2 * n} for n in range(len(progress['output']))], progress
        advanced, advanced_state = invoke('restore', checkpoint.stdout, '--steps', '1', env=STEPWISE)
        programs = {name: row for name, row in saved['objects'].items() if row['kind'] == 'program'}
        assert all(advanced_state['objects'].get(name) == row for name, row in programs.items()), 'source-object churn'
        delta = list(difflib.unified_diff(checkpoint.stdout.splitlines(), advanced.stdout.splitlines()))
        churn = sum(line.startswith(('+', '-')) and not line.startswith(('+++', '---')) for line in delta)
        assert 0 < churn < 100, ('one inner-call transition diff', churn, delta)
        _, resumed = invoke('restore', checkpoint.stdout)
        assert resumed == uninterrupted, resumed
        nested_boundary = True
        break
    assert nested_boundary, ('no nested-call iteration checkpoint exercised', observed)
    # The converse: a default-engine boundary is a stepwise state the stepwise engine resumes.
    for steps in (5, 40, 200):
        checkpoint, saved = invoke('snapshot', workload_text, '--steps', str(steps))
        assert saved['objects'][saved['machine']]['value']['status'] != 'finished', steps
        _, resumed = invoke('restore', checkpoint.stdout, env=STEPWISE)
        assert resumed == uninterrupted, (steps, resumed)

    # Linking happens at initial load. Restore must work after the original module
    # disappears; it must neither open imports nor re-run an import resolver.
    with tempfile.TemporaryDirectory(dir=h.root / 'runtime', prefix='snapshot-import-') as directory:
        base = Path(directory)
        module = base / 'helper.yaml'
        module.write_text('value: 42\n')
        source = base / 'main.yaml'
        source.write_text('helper: !call [import, "helper.yaml"]\nanswer: !ref helper.value\n')
        saved = h.helix('snapshot', str(source), '--steps', '3')
        assert saved.returncode == 0, saved
        module.unlink()
        source.unlink()
        # Transfer only the checkpoint to a distinct working directory. Embedded
        # imports must suffice even when neither source file still exists.
        destination = base / 'other-checkout'
        destination.mkdir()
        checkpoint = destination / 'machine.json'
        checkpoint.write_text(saved.stdout)
        moved = h.helix('restore', str(checkpoint), cwd=destination)
        assert moved.returncode == 0 and not moved.stderr, moved
        state = yaml.safe_load(moved.stdout)
        assert state['root']['answer'] == 42, state

    # Select a live transition bundle by its retained machine values, not by a
    # particular evaluator transition count. Each restore is a fresh process.
    migration = h.root / 'tests/programs/transform_snapshot.yaml'
    result = h.helix('snapshot', str(migration), '--steps', '0')
    assert result.returncode == 0, result
    saved_text = result.stdout
    for _ in range(30):
        result = h.helix('restore', '-', '--steps', '5000', stdin=saved_text)
        assert result.returncode == 0, result
        saved_text = result.stdout
        saved = yaml.load(saved_text, Loader=getattr(yaml, 'CSafeLoader', yaml.SafeLoader))
        machines = [(name, row['value']) for name, row in saved['objects'].items() if row['kind'] == 'machine']
        pair = next(((name, machine) for name, machine in machines
                     if len(machine['promises']) >= 2 and any(
                         other['evaluator'] == machine['evaluator'] and len(other['promises']) == 1
                         for _, other in machines)), None)
        if pair and sum(len(machine['promises']) == 1 for _, machine in machines) >= 3:
            break
    else:
        raise AssertionError('no retained migration branches and strengthened machine bundle found')
    restored = h.helix('restore', '-', stdin=saved_text)
    assert restored.returncode == 0, restored
    root = yaml.safe_load(restored.stdout)['root']
    assert root['before_result'] == root['after_result'] == 42, root
    assert root['original_result'] == {'completed': [2, 4, 6, 8], 'total': 20, 'remaining': [], 'multiplier': 2}, root
    assert root['migrated_result'] == {'completed': [2, 4, 9, 12], 'total': 27, 'remaining': [], 'multiplier': 3}, root
    assert root['receipt']['binding']['before'] == root['checkpoint'] and root['bundle']['status'] == 'accepted', root
    damaged = copy.deepcopy(saved)
    damaged['objects'][pair[0]]['value']['promises'][0] = {'string': 'invalid'}
    refused = h.helix('restore', '-', stdin=json.dumps(damaged))
    assert refused.returncode == 1 and yaml.safe_load(refused.stdout)['errors'][0]['kind'] == 'snapshot', refused

    # Reject oversized files and stdin before parsing or buffering the entire input.
    oversized = ' ' * (32 * 1024 * 1024 + 1)
    with tempfile.TemporaryDirectory(dir=h.root / 'runtime', prefix='snapshot-limit-') as directory:
        path = Path(directory) / 'oversized.yaml'
        path.write_text(oversized)
        for command, kind in [('snapshot', 'snapshot'), ('restore', 'snapshot'),
                              ('system-snapshot', 'promised_system'), ('system-restore', 'promised_system')]:
            for source in ('-', str(path)):
                result = h.helix(command, source, stdin=oversized if source == '-' else None)
                report = yaml.safe_load(result.stdout)
                assert result.returncode == 1 and not result.stderr, result
                assert report['errors'][0]['kind'] == kind, report
                assert 'input exceeds 33554432 bytes' in report['errors'][0]['message'], report

    # Compatibility and strict schema rejection; no runtime panic or host effect.
    baseline = snapshots[0]
    mutations = []
    for key, value in [('version', 0), ('version', 999), ('runtime', 'unknown'), ('machine', 'missing')]:
        changed = copy.deepcopy(baseline); changed[key] = value; mutations.append(changed)
    for name, row in baseline['objects'].items():
        if row['kind'] == 'program':
            changed = copy.deepcopy(baseline)
            changed['objects'][name]['value']['nodes'][0]['location']['path'] = ['wrong']
            mutations.append(changed)
        if row['kind'] == 'evaluator':
            location = {'source': '<root>', 'path': []}
            atomic = {'kind': 'Atomic', 'atomic': {'site': location, 'nodes': [location],
                'operation': {'kind': 'Builtin', 'name': 'step', 'values': [{'null': True}]},
                'answers': [], 'cause': None, 'predicate_failed': False}}
            collect = {'kind': 'Collect', 'site': location, 'actor': {'kind': 'Builtin', 'name': 'add'},
                       'nodes': [location], 'keys': None, 'values': []}
            for requests in ([atomic], [collect], [{'kind': 'Unknown'}], [{'kind': 'Eval', 'node': {'source': '<root>', 'path': ['missing']}}]):
                changed = copy.deepcopy(baseline); changed['objects'][name]['value']['requests'] = requests
                mutations.append(changed)
    for changed in mutations:
        result, report = invoke('restore', json.dumps(changed))
        assert result.returncode == 1 and report['errors'][0]['kind'] == 'snapshot', report
    for damaged in ('', '{', json.dumps({'status': 'finished', 'root': 42})):
        result, report = invoke('restore', damaged)
        assert result.returncode == 1 and report['errors'][0]['kind'] == 'snapshot', report

    # Written snapshots are block YAML; the loader refuses YAML features a snapshot never uses.
    written = h.helix('snapshot', '-', '--steps', '2', stdin=text).stdout
    assert written.startswith('format: helix-execution\n'), written[:80]
    anchor = written.replace('runtime: ', 'runtime: &r ', 1)
    for forged in (anchor, written.replace('runtime: ', 'runtime: !!str ', 1), written + '---\n' + written,
                   written.replace('version: 5', 'version: 5\nversion: 5', 1)):
        result, report = invoke('restore', forged)
        assert result.returncode == 1 and report['errors'][0]['kind'] == 'snapshot', (forged[:200], report)

    compatibility = (h.root / 'tests/fixtures/snapshots/v1-ready.json').read_text()
    _, restored = invoke('restore', compatibility)
    assert restored == {'status': 'finished', 'root': 42}, restored
    for spelling in (json.dumps(json.loads(compatibility), sort_keys=True), yaml.safe_dump(json.loads(compatibility))):
        _, reordered = invoke('restore', spelling)
        assert reordered == restored, reordered
    saved_error = (h.root / 'tests/fixtures/snapshots/v1-error.json').read_text()
    _, restored_error = invoke('restore', saved_error)
    expected_error = yaml.safe_load((h.root / 'tests/fixtures/snapshots/v1-error.expected.yaml').read_text())
    assert restored_error == expected_error, restored_error

    # Checkpoints written by the real version 3 and 4 runtimes (sources beside them),
    # each paused inside an active call. Version 3 holds an in-flight caught error
    # that still has its slash `path`; version 4 holds plain `BodyEnd` continuations
    # where version 5 would share bindings. Each must finish as an uninterrupted run.
    fixtures = h.root / 'tests/fixtures/snapshots'
    stock_hint = 'members: name; pass a default as the third argument to tolerate absence'
    for name, version, check in (
            ('v3-caught-error', 3, lambda root: [row if row == 2 else (row['kind'], row['hint']) for row in root['result']]
                == [('missing', stock_hint), 2, ('missing', stock_hint)]),
            ('v4-active-let', 4, lambda root: root['result'] == [[11, 12, 13], [21, 22, 23]])):
        saved = (fixtures / f'{name}.yaml').read_text()
        assert saved.startswith(f'format: helix-execution\nversion: {version}\n'), name
        _, ordinary = invoke('run', (fixtures / f'{name}.source.yaml').read_text())
        result, restored = invoke('restore', saved)
        # Saved states keep the `$call`-style spelling they were written with; a fresh run spells the
        # same singleton forms `!call`. They are the same program, so compare under one spelling.
        respelled = json.loads(re.sub(r'\$(call|ref|literal)\b', r'!\1', json.dumps(restored)))
        assert result.returncode == 0 and respelled == ordinary and check(restored['root']), (name, restored)
        # Labelled one version later, the same document skips a migration it needs.
        if version < 4:
            forged = saved.replace(f'version: {version}\n', f'version: {version + 1}\n', 1)
            _, report = invoke('restore', forged)
            assert report['errors'][0]['kind'] == 'snapshot', (name, report)
    # Shared-binding continuations exist only from version 5; an older label is refused.
    shared_source = (fixtures / 'v4-active-let.source.yaml').read_text()
    shared_checkpoint = next(saved for steps in range(20, 80)
                             for saved in [invoke('snapshot', shared_source, '--steps', str(steps))[0].stdout]
                             if 'kind: SharedBodyEnd' in saved)
    _, report = invoke('restore', shared_checkpoint.replace('version: 5\n', 'version: 4\n', 1))
    assert report['errors'][0]['kind'] == 'snapshot' and 'version 5' in report['errors'][0]['message'], report

    # Sample established language interactions against the ordinary run oracle.
    for name in ('types_function_signatures', 'shape_constraints', 'std_convergence',
                 'std_typing', 'types_type_time_preflight_forms', 'types_annotations',
                 'dogfood_errors', 'types_refinement_failures', 'nginx_ssh_request'):
        path = h.root / 'tests/cases' / f'{name}.yaml'
        ordinary = h.helix('run', '--annotations', str(path))
        counts = (0, 37, 2_000_000) if name == 'nginx_ssh_request' else (0, 37)
        for count in counts:
            saved = h.helix('snapshot', str(path), '--steps', str(count))
            assert saved.returncode in (0, 1) and not saved.stderr, saved
            restored = h.helix('restore', '-', stdin=saved.stdout)
            assert restored.returncode == ordinary.returncode and restored.stdout == ordinary.stdout, (
                name, count, {'run_exit': ordinary.returncode, 'restore_exit': restored.returncode},
                restored.stderr, ''.join(difflib.unified_diff(ordinary.stdout.splitlines(True),
                    restored.stdout.splitlines(True), fromfile='uninterrupted', tofile='restored'))[:4000])

    from tests.suites.promised_peers import verify as verify_peers
    verify_peers(h)
