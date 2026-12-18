"""Non-executing checks, canonical source preservation and framed editor protocol."""
import json
import re
import difflib
import subprocess
import traceback
from pathlib import Path

import yaml

from tests.suites import checks_docs
from tooling import coverage
from tooling.source_format import SourceLoader


def path_of(finding):
    """Slash-joined rendering of a finding's structured `reference`, for readable expectations."""
    return '/' + '/'.join(str(segment) for segment in finding['reference'])


def check(ctx):
    try:
        checks_docs.verify(ctx)
        verify_checks(ctx)
        verify_strict(ctx)
        verify_strict_selection(ctx)
        verify_bodies(ctx)
        verify_declarative_annotations(ctx)
        verify_raw_descriptors(ctx)
        verify_policy_result_fields(ctx)
        verify_string_literals(ctx)
        verify_iteration_callbacks(ctx)
        verify_name_resolution(ctx)
        verify_dotted_bindings(ctx)
        verify_imported_signatures(ctx)
        verify_polymorphic_results(ctx)
        verify_complete(ctx)
        verify_record_boundaries(ctx)
        verify_annotation_bounds(ctx)
        verify_numeric_enum_overlap(ctx)
        verify_unannotated_inference(ctx)
        verify_computed_heads(ctx)
        verify_retired_closure(ctx)
        verify_coverage(ctx)
        verify_repository_modules(ctx)
        verify_format(ctx)
        verify_source_spelling(ctx)
        verify_lsp(ctx)
        return []
    except (AssertionError, KeyError, ValueError, subprocess.TimeoutExpired) as error:
        return [f"static tooling: {located(error)}"]


def located(error):
    """Name the failing check and statement; an assertion's message is often only data."""
    suites = Path(__file__).parent
    frames = [frame for frame in traceback.extract_tb(error.__traceback__)
              if Path(frame.filename).parent == suites]
    detail = f"{type(error).__name__}: {error}"
    if not frames:
        return detail
    frame = frames[-1]
    where = f"{frame.name} at {Path(frame.filename).relative_to(suites.parent.parent)}:{frame.lineno}"
    return f"{where}: `{frame.line}`\n{detail}"


def verify_checks(ctx):
    result = ctx.helix('check', '-', stdin='!literal {value: !call [add, 1, 2], nested: !ref x}')
    report = yaml.safe_load(result.stdout)
    assert result.returncode == 0 and not report['diagnostics'] and len(report['warnings']) == 2, report
    assert all(w['kind'] == 'literal-data' and 'will not execute' in w['message'] for w in report['warnings']), report
    clean = yaml.safe_load(ctx.helix('check', '-', stdin='!literal {value: 2}').stdout)
    assert clean['warnings'] == [], clean
    # Check links imports as run does, so a missing module is rejected even where unreached.
    result = ctx.helix('check', '-', stdin='{"!call": [{"!call": ["fn", [], {"!call": ["import", "does-not-exist.yaml"]}]}]}')
    report = yaml.safe_load(result.stdout)
    assert result.returncode == 1 and [(d['kind'], path_of(d)) for d in report['diagnostics']] == [('import', '/!call/0/!call/2/!call/1')], result
    for source in ('{"!call": ["div", 1, 0]}',
                   '{"!call": ["until", {"!call": ["fn", ["x"], false]}, {"!call": ["fn", ["x"], {"!ref": "x"}]}, 0]}',
                   '{"!call": ["fn", ["add"], 42]}', '["add", 1]'):
        result = ctx.helix('check', '-', stdin=source)
        report = yaml.safe_load(result.stdout)
        assert result.returncode == 0 and report['mode'] == 'static' and report['diagnostics'] == [], result
    result = ctx.helix('check', '-', stdin='{"unused": {"!call": ["fn", [], {"!call": ["add", 1]}]}, "lazy": {"!call": ["if", true, 42, {"!call": ["sub", 1]}]}}')
    report = yaml.safe_load(result.stdout)
    assert result.returncode == 1 and [path_of(d) for d in report['diagnostics']] == ['/lazy/!call/3', '/unused/!call/2'], result
    # A locally bound `fn` is an ordinary call; its list argument is not a
    # parameter declaration and must be inspected for unbound references.
    source = '!call [let, {fn: !call [fn, [x], !ref x]}, !call [fn, [!ref missing]]]'
    result = ctx.helix('check', '-', stdin=source)
    report = yaml.safe_load(result.stdout)
    assert result.returncode == 1 and any('missing' in d['message'] for d in report['diagnostics']), report
    # Body inference must respect the source pass's arity rejection before
    # indexing operands, including special forms and collection operations.
    for operands in (['map'], ['filter', 42], ['if'], ['let'], ['type_time'],
                     ['map', 42, [], 'extra']):
        result = ctx.helix('check', '-', stdin=json.dumps({'!call': operands}))
        report = yaml.safe_load(result.stdout)
        assert result.returncode == 1 and report['mode'] == 'static', result
        assert any(item['kind'] == 'arity' and operands[0] in item['message']
                   for item in report['diagnostics']), (operands, report)
    for source in ('[', 'x: 1\nx: 2\n'):
        result = ctx.helix('check', '-', stdin=source)
        assert result.returncode == 1 and yaml.safe_load(result.stdout)['diagnostics'][0]['kind'] == 'parse', result
    result = ctx.helix('check', '--evaluate', '-', stdin='{"!call": ["div", 1, 0]}')
    assert result.returncode == 1 and yaml.safe_load(result.stdout)['status'] == 'error', result
    schema = ctx.helix('schema')
    assert schema.returncode == 0 and json.loads(schema.stdout) == json.loads((ctx.root / 'src/tooling/analysis/helix.schema.json').read_text()), schema


def verify_strict(ctx):
    """Strict scalar analysis fails closed at every unsupported source boundary."""
    accepted = [
        '!call [fn, [[x, !ref integer]], !call [add, !ref x, 1], !ref integer]',
        '!call [fn, [[x, !ref boolean]], !call [if, !ref x, 1.0, 2.0], !ref float]',
        '!call [fn, [], !call [div, 1, 0], !ref integer]',
    ]
    rejected = [
        '!call [fn, [[x, !ref integer]], !ref x, !ref boolean]',
        '!call [fn, [x], !ref x, !ref integer]',
        '!call [fn, [], 1]',
        '!call [fn, [], !call [len, []], !ref integer]',
        '!call [fn, [], !call [import, "std:list"], !ref integer]',
        '!call [fn, [[add, !ref integer]], !call [add, 1, 2], !ref integer]',
        '!call [fn, [], !call [!call [fn, [], 1]], !ref integer]',
        '!call [fn, [], !ref missing, !ref integer]',
        'value: 1',
        '[',
    ]
    for source in accepted + rejected:
        result = ctx.helix('check', '--strict', '-', stdin=source)
        report = yaml.safe_load(result.stdout)
        assert report['mode'] == 'strict-scalar' and report['claim'].startswith('source-local'), report
        if source in accepted:
            assert result.returncode == 0 and report['status'] == 'ok' and not report['unchecked'] and not report['diagnostics'], (source, report)
        else:
            assert result.returncode == 1 and (report['unchecked'] or report['diagnostics']), (source, report)
            assert report['status'] == ('error' if report['diagnostics'] else 'incomplete'), (source, report)


def verify_strict_selection(ctx):
    """A selected scalar function must include every reachable local dependency."""
    module = """
outer: !call [fn, [[x, !ref integer]], !call [inner, !ref x], !ref integer]
inner: !call [fn, [[n, !ref integer]], !call [add, !ref n, !ref offset], !ref integer]
offset: 1
unrelated: !call [effect, clock, ~]
"""
    result = ctx.helix('check', '--strict', '--function', 'outer', '-', stdin=module)
    report = yaml.safe_load(result.stdout)
    assert result.returncode == 0 and report['status'] == 'ok' and report['functions'] == ['inner', 'outer'], report
    assert [item['function'] for item in report['contracts']] == ['inner', 'outer'] and all(item['evidence']['inferred_result'] == 'integer' and not item['evidence']['unresolved'] for item in report['contracts']), report
    assert {(item['function'], item['call']) for item in report['calls']} == {('inner', 'add'), ('outer', 'inner')} and all(item['evidence']['inferred_result'] == 'integer' and not item['evidence']['unresolved'] for item in report['calls']), report
    bad_modules = [
        module.replace('!call [add, !ref n, !ref offset]', '!call [effect, clock, ~]'),
        module.replace('!call [add, !ref n, !ref offset]', '!call [add, !ref n, false]'),
        module.replace('!call [inner, !ref x]', '!call [inner, !ref x, 1]'),
        module.replace('offset: 1', 'offset: !call [import, "std:list"]'),
        module + 'integer: boolean\n',
        module + 'add: !call [fn, [[a, !ref integer], [b, !ref integer]], true, !ref boolean]\n',
        module.replace('inner: !call [fn, [[n, !ref integer]]', 'inner: !call [fn, [[n, !ref integer], [n, !ref integer]]'),
    ]
    for source in bad_modules:
        result = ctx.helix('check', '--strict', '--function', 'outer', '-', stdin=source)
        report = yaml.safe_load(result.stdout)
        assert result.returncode == 1 and not report['functions'], (source, report)
        assert report['status'] == ('error' if report['diagnostics'] else 'incomplete'), (source, report)
    absent = ctx.helix('check', '--strict', '--function', 'missing', '-', stdin=module)
    assert absent.returncode == 1 and yaml.safe_load(absent.stdout)['unchecked'], absent
    recursive = """f: !call [fn, [[x, !ref integer]], !call [if, !call [eq, !ref x, 0], 0, !call [f, !call [sub, !ref x, 1]]], !ref integer]
"""
    result = ctx.helix('check', '--strict', '--function', 'f', '-', stdin=recursive)
    report = yaml.safe_load(result.stdout)
    assert result.returncode == 0 and report['functions'] == ['f'], report
    mutual = """a: !call [fn, [[x, !ref integer]], !call [if, !call [eq, !ref x, 0], 0, !call [b, !call [sub, !ref x, 1]]], !ref integer]
b: !call [fn, [[x, !ref integer]], !call [a, !ref x], !ref integer]
"""
    result = ctx.helix('check', '--strict', '--function', 'a', '-', stdin=mutual)
    report = yaml.safe_load(result.stdout)
    assert result.returncode == 0 and report['functions'] == ['a', 'b'], report


def static_report(ctx, source):
    result = ctx.helix('check', '-', stdin=source)
    return result.returncode, yaml.safe_load(result.stdout)


def verify_coverage(ctx):
    """`inspect coverage` counts per file and kind, skips recorded expectations, keeps
    rejected programs as counted `error` files and records a file with no report."""
    fixture = ctx.root / 'runtime' / 'static-coverage'
    fixture.mkdir(parents=True, exist_ok=True)
    for stale in fixture.iterdir():
        stale.unlink()
    (fixture / 'clean.yaml').write_text('!call [expect, 1, integer]\n')
    (fixture / 'clean.expected.yaml').write_text('not: [a program\n')
    (fixture / 'possible.yaml').write_text('!call [fn, [[xs, list]], !call [expect, !call [get, !ref xs, 0], integer]]\n')
    (fixture / 'rejected.yaml').write_text('!call [expect, 1, string]\n')
    (fixture / 'missing.yaml').symlink_to('does-not-exist.yaml')
    files = {Path(f['path']).name: f for f in coverage.measure(ctx, ('runtime/static-coverage',))}
    assert sorted(files) == ['clean.yaml', 'missing.yaml', 'possible.yaml', 'rejected.yaml'], files
    counts = {name: (f['status'], f.get('diagnostics'), f.get('unchecked')) for name, f in files.items()}
    assert counts == {'clean.yaml': ('ok', 0, 0), 'possible.yaml': ('ok', 0, 1), 'rejected.yaml': ('error', 1, 0),
                      'missing.yaml': ('unreported', None, None)}, counts
    assert files['missing.yaml']['exit_code'] == 2, files['missing.yaml']
    totals = coverage.summary(list(files.values()))
    assert (totals['complete'], totals['unchecked'], totals['statuses']) == (1, 1, {'error': 1, 'ok': 2, 'unreported': 1}), totals


def verify_repository_modules(ctx):
    """Exercise the checker on the policy that develops Helix, including unused bodies.

    Unproved obligations remain visible in the saved reports; they are not failures
    or claims that the module has been proved safe. Measurement is shared with
    `inspect coverage`, so the gate and the report cannot disagree about a file.
    """
    destination = ctx.root / 'runtime' / 'static'
    destination.mkdir(exist_ok=True)
    files = coverage.measure(ctx, ('std', 'tooling'))
    assert files, 'no repository Helix modules discovered'
    failures = []
    for item in files:
        relative = Path(item['path'])
        artifact = destination / f'{relative.parent.name}-{relative.stem}.yaml'
        if item['status'] == 'unreported':
            failures.append(f'{relative}: no static report (exit {item["exit_code"]}): {item["stderr"]}')
            continue
        artifact.write_text(yaml.safe_dump(item['report'], allow_unicode=True, sort_keys=False))
        if item['status'] != 'ok' or item['diagnostics']:
            failures.append(f'{relative}: {item["report"]["diagnostics"]}; report: {artifact.relative_to(ctx.root)}')
    assert not failures, '\n'.join(failures)
    totals = coverage.summary(files)
    print(f'static: {totals["files"]} repository modules checked; {totals["unchecked"] + totals["exhausted"]} unproved obligations; '
          'reports: runtime/static/; `inspect coverage` adds tests/')


def verify_bodies(ctx):
    """Annotated bodies and call sites are checked without running: definite mismatches fail,
    possible ones and unanalyzable code are listed as unchecked."""
    def fn(params, body, result=None):
        return {'!call': ['fn', params, body] + ([result] if result else [])}
    integers = {'!call': ['list_of', 'integer']}
    ok = {
        'literal result': fn([], 1, 'integer'),
        'parameter result': fn([['x', 'integer']], {'!ref': 'x'}, 'integer'),
        'arithmetic widening': fn([['x', 'integer']], {'!call': ['add', {'!ref': 'x'}, 1.5]}, 'float'),
        'branches': fn([['x', 'boolean']], {'!call': ['if', {'!ref': 'x'}, 1, 'no']}, {'!call': ['union', 'integer', 'string']}),
        'call': {'f': fn([['x', 'integer']], {'!ref': 'x'}, 'integer'), 'v': {'!call': ['f', 2]}},
        # Builtin calls have their registered prototypes; collection reads keep element types.
        'builtin result': fn([], {'!call': ['len', [1, 2]]}, 'integer'),
        'record is a map': fn([], {'!call': ['len', {'a': 1}]}, 'integer'),
        'list element': fn([['xs', integers]], {'!call': ['get', {'!ref': 'xs'}, 0]}, 'integer'),
        'map value': fn([['m', {'!call': ['map_of', 'integer', 'string']}]], {'!call': ['get', {'!ref': 'm'}, 'k']}, 'integer'),
        'record values': fn([], {'!call': ['values', {'a': 1, 'b': 2}]}, integers),
        'absent field default': fn([], {'!call': ['get', {'a': 1}, 'b', 'x']}, 'string'),
    }
    for name, source in ok.items():
        code, report = static_report(ctx, json.dumps(source))
        assert code == 0 and report['diagnostics'] == [] and report['unchecked'] == [], (name, report)
    bad = {
        'result mismatch': (fn([], 'a', 'integer'), 'type'),
        'operand mismatch': (fn([['x', 'string']], {'!call': ['add', {'!ref': 'x'}, 1]}), 'type'),
        'argument mismatch': ({'f': fn([['x', 'integer']], {'!ref': 'x'}), 'v': {'!call': ['f', 'no']}}, 'type'),
        'call arity': ({'f': fn([['x', 'integer']], {'!ref': 'x'}), 'v': {'!call': ['f', 1, 2]}}, 'type'),
        'effect in region': ({'!call': ['type_time', {'!call': ['effect', 'read_file', 'x']}]}, 'type'),
        'builtin argument': (fn([], {'!call': ['len', 7]}), 'type'),
        'list index': (fn([['xs', integers]], {'!call': ['get', {'!ref': 'xs'}, 'a']}), 'type'),
        'element result': (fn([['xs', integers]], {'!call': ['get', {'!ref': 'xs'}, 0]}, 'string'), 'type'),
        'undeclared field': (fn([], {'!call': ['get', {'a': 1}, 'b']}), 'type'),
    }
    for name, (source, kind) in bad.items():
        code, report = static_report(ctx, json.dumps(source))
        assert code == 1 and report['diagnostics'] and report['diagnostics'][0]['kind'] == kind, (name, report)
    effectful = fn([], {'!call': ['effect', 'clock', None]})
    # A provider factory constructs effectful callbacks in a pure region. Construction
    # and invocation must remain distinct, including named and inline function values.
    factories = [
        {'!call': ['type_time', effectful]},
        {'factory': fn([], {'apply': effectful}), 'value': {'!call': ['type_time', {'!call': ['factory']}]}},
        {'callback': effectful, 'value': {'!call': ['type_time', {'!ref': 'callback'}]}},
    ]
    for source in factories:
        code, report = static_report(ctx, json.dumps(source))
        assert code == 0 and report['diagnostics'] == [] and report['unchecked'] == [], report
    invocations = [
        {'!call': ['type_time', {'!call': ['call', effectful]}]},
        {'callback': effectful, 'value': {'!call': ['type_time', {'!call': ['callback']}]}},
        {'callback': fn(['x'], {'!call': ['effect', 'clock', None]}),
         'value': {'!call': ['type_time', {'!call': ['map', {'!ref': 'callback'}, [1]]}]}},
    ]
    for source in invocations:
        code, report = static_report(ctx, json.dumps(source))
        assert code == 1 and any(d['kind'] == 'type' for d in report['diagnostics']), report
    computed = {'callback': {'!call': ['if', True, effectful, fn([], 42)]},
                'value': {'!call': ['type_time', {'!call': ['callback']}]}}
    code, report = static_report(ctx, json.dumps(computed))
    assert report['diagnostics'] or report['unchecked'], report
    # An opaque call used as a numeric operand leaves the operand contract unresolved.
    code, report = static_report(ctx, json.dumps(fn(['f'], {'!call': ['add', {'!call': ['f']}, 1]})))
    assert code == 0 and any('operand has no static type' in row['message'] for row in report['unchecked']), report
    # A union argument may or may not satisfy the parameter: not an error, but not silent.
    code, report = static_report(ctx, json.dumps({'f': fn([['x', 'integer']], {'!ref': 'x'}),
        'g': fn([['y', {'!call': ['union', 'integer', 'string']}], ], {'!call': ['f', {'!ref': 'y'}]})}))
    assert code == 0 and report['diagnostics'] == [] and [d['kind'] for d in report['unchecked']] == ['unchecked'], report


def verify_policy_result_fields(ctx):
    """Plain check catches malformed report fields in the actual development policy."""
    import copy

    original = ctx.root / 'tooling' / 'test_policy.yaml'
    process = ctx.helix('check', str(original.relative_to(ctx.root)))
    report = yaml.safe_load(process.stdout)
    assert process.returncode == 0 and report['mode'] == 'static' and report['diagnostics'] == [], report
    policy = yaml.load(original.read_text(), SourceLoader)
    destination = ctx.root / 'runtime' / 'static' / 'policy-mutations'
    destination.mkdir(parents=True, exist_ok=True)
    for operation, field, value in [('result', 'status', 17), ('report', 'exit_code', 'zero'),
                                    ('report', 'command', 'tests')]:
        mutated = copy.deepcopy(policy)
        body = mutated[operation]['!call'][2]['!call']
        if operation == 'result':
            assert body[0] == 'set' and body[2] == field, body
            body[3] = value
        else:
            assert body[0] == 'let' and field in body[2], body
            body[2][field] = value
        source = destination / f'{operation}-{field}.yaml'
        source.write_text(json.dumps(mutated, indent=2))
        process = ctx.helix('check', str(source.relative_to(ctx.root)))
        source.with_suffix('.report.yaml').write_text(process.stdout)
        report = yaml.safe_load(process.stdout)
        assert report['mode'] == 'static', (operation, report)
        relevant = [item for item in report['diagnostics']
                    if item['kind'] == 'type' and path_of(item).startswith(f'/{operation}/!call/2')
                    and (field in item['message'] or field in path_of(item))]
        assert process.returncode == 1 and relevant, (operation, field, report)
        assert all(item['line'] > 0 and item['column'] > 0 for item in relevant), relevant
        if field == 'command':
            from tests.suites.source_contracts import location
            path = '/report/!call/2/!call/2/command'
            assert any(path_of(item) == path and (item['line'], item['column']) ==
                       location(source.read_text(), path) for item in relevant), relevant


def verify_string_literals(ctx):
    """Retain bounded string alternatives without claiming uncertain values fail."""
    from tests.suites.source_contracts import location

    def call(actor, *args):
        return {'!call': [actor, *args]}

    def fn(params, body, result):
        return call('fn', params, body, result)

    for annotation in ('string', call('enum', 'test', 'other'), call('literal', 'test')):
        code, report = static_report(ctx, json.dumps(fn([], 'test', annotation)))
        assert code == 0 and report['diagnostics'] == [] and report['unchecked'] == [], report
    for body, params in (({'!ref': 'value'}, [['value', 'string']]),
                         (call('if', {'!ref': 'flag'}, 'test', 'other'), [['flag', 'boolean']])):
        code, report = static_report(ctx, json.dumps(fn(params, body, call('literal', 'test'))))
        assert code == 0 and report['diagnostics'] == [] and report['unchecked'], report
    expected_record = call('record', 'command', call('literal', 'test'))
    wrapped = call('let', {}, call('type_time', call('let', {}, {'command': 'tests'})))
    source = json.dumps(fn([], wrapped, expected_record), indent=2)
    code, report = static_report(ctx, source)
    path = '/!call/2/!call/2/!call/1/!call/2/command'
    assert code == 1 and any(item['kind'] == 'type' and path_of(item) == path and
                            (item['line'], item['column']) == location(source, path)
                            for item in report['diagnostics']), report
    # References and unknown values keep blame on the function body: locating a
    # field must not chase a parameter declaration or invent a source child.
    wrong_record = call('record', 'command', call('literal', 'tests'))
    for params, definite in (([['value', wrong_record]], True), (['value'], False)):
        source = json.dumps(fn(params, {'!ref': 'value'}, expected_record), indent=2)
        code, report = static_report(ctx, source)
        findings = report['diagnostics'] if definite else report['unchecked']
        assert code == int(definite) and any(path_of(item) == '/!call/2' and
            (item['line'], item['column']) == location(source, '/!call/2') for item in findings), report
    # Numeric inference retains its existing kind-level behavior.
    for body, annotation, valid in ((1, 'integer', True), (1.0, 'integer', False)):
        code, report = static_report(ctx, json.dumps(fn([], body, annotation)))
        assert code == int(not valid) and bool(report['diagnostics']) == (not valid), report

    # The string bound measures UTF-8 bytes, not character count. Widening is
    # uncertainty, never an assertion that a long string satisfies a literal.
    for text, exact in (('é' * 128, True), ('é' * 128 + 'a', False)):
        code, report = static_report(ctx, json.dumps(fn([], text, call('literal', 'other'))))
        assert code == int(exact) and bool(report['diagnostics']) == exact, report
        if not exact:
            assert report['unchecked'], report

    callback = fn([['n', 'integer']], {'!ref': 'n'}, 'integer')
    for count in (32, 33):
        values = [f'value-{index}' for index in range(count)]
        code, report = static_report(ctx, json.dumps(call('map', callback, values)))
        assert code == int(count == 32) and bool(report['diagnostics']) == (count == 32), report
        if count == 33:
            assert report['unchecked'], report
    # Record alternatives obey the same local sequence budget. Children after
    # widening must still be visited so independent mistakes remain visible.
    records = [{f'field-{index}': index} for index in range(40)]
    code, report = static_report(ctx, json.dumps(call('map', callback, records)))
    assert code == 0 and report['diagnostics'] == [] and report['unchecked'], report
    records.append({'bad': call('add', 'not numeric', 1)})
    code, report = static_report(ctx, json.dumps(call('map', callback, records)))
    assert code == 1 and any(item['kind'] == 'type' and
                            path_of(item) == '/!call/2/40/bad/!call/1'
                            for item in report['diagnostics']), report

    # These small source DAGs describe exponentially large inferred trees when
    # reused aliases are expanded. The normal process timeout bounds the check;
    # no runtime evaluation or machine-dependent performance threshold is needed.
    for shape in ('list', 'record'):
        def pair(left, right):
            return [left, right] if shape == 'list' else {'left': left, 'right': right}

        bindings = {'a0': pair('a', 'b'), 'b0': pair('b', 'a')}
        for depth in range(1, 21):
            left, right = {'!ref': f'a{depth - 1}'}, {'!ref': f'b{depth - 1}'}
            bindings[f'a{depth}'] = pair(left, right)
            bindings[f'b{depth}'] = pair(right, left)
        annotation = (call('list_of', 'any') if shape == 'list' else
                      call('record', 'left', 'any', 'right', 'any'))
        source = call('let', bindings, fn([], {'!ref': 'a20'}, annotation))
        code, report = static_report(ctx, json.dumps(source))
        assert code == 0 and report['diagnostics'] == [], (shape, report)
        # The offending operand sits inside the shared graph, not in a separate
        # top-level expression that could bypass bounded inference entirely.
        bindings['b0'] = pair('b', call('add', 'not numeric', 1))
        code, report = static_report(ctx, json.dumps(source))
        path = '/!call/1/b0/' + ('1' if shape == 'list' else 'right') + '/!call/1'
        assert code == 1 and any(item['kind'] == 'type' and path_of(item) == path
                                for item in report['diagnostics']), (shape, report)

    # Reusing a long-key record is compact source but its expanded inferred
    # field names exceed the aggregate byte budget before the node budget.
    bindings = {'child': {'k' * 4096: 'value'}}
    bindings['wide'] = {f'field-{index}': {'!ref': 'child'} for index in range(300)}
    narrow = call('record', 'field-0', call('record', 'k' * 4096, 'string'))
    source = call('let', bindings, fn([], {'!ref': 'wide'}, narrow))
    code, report = static_report(ctx, json.dumps(source))
    assert code == 0 and report['diagnostics'] == [] and report['unchecked'], report


def verify_raw_descriptors(ctx):
    """Ordinary descriptor data is checked without evaluating source-looking data."""
    def call(actor, *args):
        return {'!call': [actor, *args]}

    record = {'type': 'record', 'fields': {'name': 'string'}}
    for program in (call('expect', {'name': 7}, record),
                    call('let', {'schema': record}, call('expect', {'name': 7}, {'!ref': 'schema'})),
                    call('expect', 1, {'!literal': {'type': 'list', 'of': 'integer'}})):
        code, report = static_report(ctx, json.dumps(program))
        assert code == 1 and any(row['kind'] == 'type' for row in report['diagnostics']), report
    for descriptor in ({'type': 'list'}, {'type': 'record', 'fields': {'bad': 3}},
                       {'!literal': {'type': 'unknown'}}):
        code, report = static_report(ctx, json.dumps(call('expect', 1, descriptor)))
        assert code == 1 and any(path_of(row) == '/!call/2' and 'invalid type declaration' in row['message']
                                 for row in report['diagnostics']), report
    for descriptor in (record, {'!literal': record}):
        code, report = static_report(ctx, json.dumps(call('expect', {'name': 'valid'}, descriptor)))
        assert code == 0 and not report['diagnostics'] and not report['unchecked'], report

    hostile = {'!call': ['raise', 'must_not_execute', 'opaque data']}
    opaque = call('expect', {'!literal': hostile}, {'!literal': {'type': 'literal', 'value': hostile}})
    code, report = static_report(ctx, json.dumps(opaque))
    assert code == 0 and not report['diagnostics'] and report['unchecked'], report
    ran = ctx.helix('run', '-', stdin=json.dumps(opaque))
    assert ran.returncode == 0 and yaml.safe_load(ran.stdout)['root'] == hostile, ran

    default = {'type': 'record', 'fields': {'value': {'type': 'default', 'of': 'integer', 'default': 'bad'}}}
    code, report = static_report(ctx, json.dumps(call('expect', {'value': 1}, default)))
    assert code == 0 and not report['diagnostics'] and any('default' in row['message'] for row in report['unchecked']), report
    # Constructed field defaults and secret handles reach the descriptor parser like raw data:
    # a defaulted field's type is checked, and a secret handle is definitely not a type.
    defaulted = call('record', 'value', call('default', 'integer', 1))
    code, report = static_report(ctx, json.dumps(call('expect', {'value': 'text'}, defaulted)))
    assert code == 1 and any(row['kind'] == 'type' for row in report['diagnostics']), report
    code, report = static_report(ctx, json.dumps(call('expect', 1, call('secret', 'vault/key'))))
    assert code == 1 and any(path_of(row) == '/!call/2' and 'invalid type declaration' in row['message']
                             for row in report['diagnostics']), report
    oversized = {'type': 'literal', 'value': 'x' * 1_000_001}
    code, report = static_report(ctx, json.dumps(call('expect', 'x', {'!literal': oversized})))
    assert code == 0 and not report['diagnostics'] and report['unchecked'], report


def verify_iteration_callbacks(ctx):
    """Callback obligations distinguish known nonempty inputs from possible emptiness."""
    import copy
    from tests.suites.source_contracts import location

    original = yaml.load((ctx.root / 'tooling' / 'test_policy.yaml').read_text(), SourceLoader)
    destination = ctx.root / 'runtime' / 'static' / 'policy-mutations'
    destination.mkdir(parents=True, exist_ok=True)
    callback_path = '/report/!call/2/!call/1/processed_results/!call/1'
    for label, definite in (('callback-parameter', False), ('nonempty-map-input', True)):
        policy = copy.deepcopy(original)
        if definite:
            policy['report']['!call'][2]['!call'][1]['processed_results']['!call'][2] = [1]
        else:
            policy['result']['!call'][1][0][1] = 'integer'
        source = json.dumps(policy, indent=2)
        path = destination / f'{label}.yaml'
        path.write_text(source)
        process = ctx.helix('check', str(path.relative_to(ctx.root)))
        path.with_suffix('.report.yaml').write_text(process.stdout)
        report = yaml.safe_load(process.stdout)
        findings = report['diagnostics'] if definite else report['unchecked']
        relevant = [item for item in findings if path_of(item) == callback_path]
        # An integer parameter also makes `result`'s own body certainly fail (`set`, `has`, `get`
        # on an integer), so the process fails either way; only the callback obligation differs.
        assert process.returncode == 1 and report['mode'] == 'static' and relevant, (label, report)
        assert all(item['kind'] == ('type' if definite else 'unchecked') and
                   (item['line'], item['column']) == location(source, callback_path) for item in relevant), relevant
        if not definite:
            assert report['diagnostics'] and all(path_of(item).startswith('/result/!call/2/')
                                                 for item in report['diagnostics']), report

    def call(actor, *args):
        return {'!call': [actor, *args]}

    def fn(params, body, result=None):
        return call('fn', params, body, *([result] if result is not None else []))

    increment = fn([['n', 'integer']], call('add', {'!ref': 'n'}, 1), 'integer')
    positive = fn([['n', 'integer']], call('gt', {'!ref': 'n'}, 0), 'boolean')
    for actor, callback, expected in (('map', increment, [1, 2]), ('filter', positive, [1])):
        function = fn([], call(actor, callback, [0, 1]), call('list_of', 'integer'))
        code, report = static_report(ctx, json.dumps(function))
        assert code == 0 and report['diagnostics'] == [] and report['unchecked'] == [], (actor, report)
        process = ctx.helix('run', '-', stdin=json.dumps(call(function)))
        assert process.returncode == 0 and yaml.safe_load(process.stdout)['root'] == expected, process

    wrong_input = fn([['n', 'string']], {'!ref': 'n'}, 'string')
    wrong_predicate = fn([['n', 'integer']], 'not boolean', 'string')
    for expression, path in ((call('map', wrong_input, [1]), '/!call/1'),
                             (call('filter', wrong_predicate, [1]), '/!call/1'),
                             (call('map', fn(['a', 'b'], None), [1]), '/!call/1'),
                             (call('map', increment, {}), '/!call/2')):
        code, report = static_report(ctx, json.dumps(expression))
        assert code == 1 and any(item['kind'] == 'type' and path_of(item) == path
                                 for item in report['diagnostics']), report

    # Callback operands are values: a scalar spelling does not resolve a binding.
    for callback, valid in (({'!ref': 'increment'}, True), ('increment', False)):
        expression = call('let', {'increment': increment}, call('map', callback, [1]))
        code, report = static_report(ctx, json.dumps(expression))
        assert code == int(not valid), report
        if valid:
            assert report['diagnostics'] == [] and report['unchecked'] == [], report
            process = ctx.helix('run', '-', stdin=json.dumps(expression))
            assert process.returncode == 0 and yaml.safe_load(process.stdout)['root'] == [2], process
        else:
            assert any(item['kind'] == 'type' and path_of(item) == '/!call/2/!call/1'
                       for item in report['diagnostics']), report

    # Empty input never invokes or even resolves the callback at runtime.
    for actor, callback in (('map', wrong_input), ('filter', wrong_predicate),
                            ('map', fn(['a', 'b'], None)), ('filter', 42)):
        expression = call(actor, callback, [])
        code, report = static_report(ctx, json.dumps(expression))
        assert code == 0 and report['diagnostics'] == [], report
        process = ctx.helix('run', '-', stdin=json.dumps(expression))
        assert process.returncode == 0 and yaml.safe_load(process.stdout)['root'] == [], process

    for callback in (fn(['n'], {'!ref': 'n'}), call('if', True, increment, increment)):
        function = fn([], call('map', callback, [1]), call('list_of', 'integer'))
        code, report = static_report(ctx, json.dumps(function))
        assert code == 0 and report['diagnostics'] == [] and report['unchecked'], report

    # A union element summary overlaps the callback input; it does not establish
    # that every possible element fails, even when the source list is nonempty.
    code, report = static_report(ctx, json.dumps(call('map', increment, [1, 'two'])))
    assert code == 0 and report['diagnostics'] == [] and any(
        path_of(item) == '/!call/1' for item in report['unchecked']), report


def verify_declarative_annotations(ctx):
    """All written annotation obligations are checked or explicitly unresolved."""
    from tests.suites.source_contracts import location

    def call(actor, *args):
        return {'!call': [actor, *args]}

    source = {
        'a': call('expect', 'wrong', 'integer'),
        'b': call('expect', {'name': 7}, call('record', 'name', 'string')),
        'c': call('fn', [], False, 'string'),
        'dynamic_value': call('expect', call('effect', 'time', None), 'integer'),
        'dynamic_type': call('expect', 1, call('if', True, 'integer', 'string')),
        'uncalled': call('fn', [['value', call('if', True, 'integer', 'string')]], None),
    }
    text = json.dumps(source, indent=2)
    code, report = static_report(ctx, text)
    assert code == 1, report
    expected = {'/a/!call/1', '/b/!call/1/name', '/c/!call/2'}
    assert {path_of(item) for item in report['diagnostics']} == expected, report
    for item in report['diagnostics']:
        assert (item['line'], item['column']) == location(text, path_of(item)), item
    assert {'/dynamic_value/!call/1', '/dynamic_type/!call/2', '/uncalled/!call/1/0/1'} <= {
        path_of(item) for item in report['unchecked']}, report
    assert 'root' not in report and 'pending_effect' not in report, report

    for annotation in ('UnknownType', 7, call('list_of', 'UnknownType')):
        for expression, path in (
            (call('expect', 1, annotation), '/!call/2'),
            (call('fn', [['value', annotation]], None), '/!call/1/0/1'),
            (call('fn', [], None, annotation), '/!call/3'),
        ):
            text = json.dumps(expression, indent=2)
            code, report = static_report(ctx, text)
            assert code == 1 and any(path_of(item) == path and 'invalid type declaration' in item['message']
                                     for item in report['diagnostics']), report
            assert not any(path_of(item) == path for item in report['unchecked']), report
            assert all((item['line'], item['column']) == location(text, path_of(item))
                       for item in report['diagnostics']), report

    # An annotation preserves the underlying value type for later obligations.
    valid = call('fn', [], call('expect', 7, 'integer'), 'integer')
    code, report = static_report(ctx, json.dumps(valid))
    assert code == 0 and not report['diagnostics'] and not report['unchecked'], report
    opaque = {'!literal': call('expect', 'wrong', 'integer')}
    code, report = static_report(ctx, json.dumps(opaque))
    assert code == 0 and not report['diagnostics'] and not report['unchecked'], report

    # Reuse production robustness generation, but exercise plain static check.
    # Neither effects nor a computed annotation may be executed by these checks.
    damaged = json.dumps(call('fn', [['x', 'integer']],
        call('expect', call('add', {'!ref': 'x'}, 1), 'integer'), 'integer'))
    for variant in ctx.mutations(damaged):
        process = ctx.helix('check', '-', stdin=variant)
        result = yaml.safe_load(process.stdout)
        assert process.returncode in (0, 1) and not process.stderr, process
        assert isinstance(result, dict) and result.get('version') == 1 and result.get('mode') == 'static', process
        assert isinstance(result.get('diagnostics'), list) and isinstance(result.get('unchecked'), list), result
        assert result['status'] == ('error' if process.returncode else 'ok'), result
        assert bool(result['diagnostics']) == bool(process.returncode), result


def verify_name_resolution(ctx):
    """Prove absent lexical names without guessing dynamic member contents."""
    import copy
    from tests.suites.source_contracts import location

    original = yaml.load((ctx.root / 'tooling' / 'test_policy.yaml').read_text(), SourceLoader)
    destination = ctx.root / 'runtime' / 'static' / 'policy-mutations'
    destination.mkdir(parents=True, exist_ok=True)
    for name, typo, path in (
        ('report-result-reference', 'processed_result', '/report/!call/2/!call/2/results'),
        ('report-map-callback', 'reslut', '/report/!call/2/!call/1/processed_results/!call/1'),
    ):
        mutated = copy.deepcopy(original)
        body = mutated['report']['!call'][2]['!call']
        target = body[2]['results'] if name == 'report-result-reference' else body[1]['processed_results']['!call'][1]
        assert target == {'!ref': 'processed_results' if name == 'report-result-reference' else 'result'}, target
        target['!ref'] = typo
        # Flow mappings give both YAML parsers the same explicit node marker.
        source = json.dumps(mutated, indent=2)
        fixture = destination / f'{name}.yaml'
        fixture.write_text(source)
        process = ctx.helix('check', str(fixture.relative_to(ctx.root)))
        fixture.with_suffix('.report.yaml').write_text(process.stdout)
        report = yaml.safe_load(process.stdout)
        relevant = [item for item in report['diagnostics'] if item['kind'] == 'unbound' and path_of(item) == path]
        assert process.returncode == 1 and report['mode'] == 'static' and relevant, (name, report)
        assert all(typo in item['message'] and (item['line'], item['column']) == location(source, path)
                   for item in relevant), (name, relevant)

    def call(actor, *args):
        return {'!call': [actor, *args]}

    def ref(name):
        return {'!ref': name}

    possible = {
        'exact_dotted_binding': {'answer.value': 42, 'copy': ref('answer.value')},
        'exact_dotted_callback': {'answer.value': call('fn', [], 42), 'copy': call('answer.value')},
        'dotted_parameter': call('fn', ['row'], ref('row.member')),
        'parameter_callback': call('fn', ['callback'], call('callback', 1)),
        'captured_parameter': call('fn', ['outer'], call('fn', ['inner'], call('add', ref('outer'), ref('inner')))),
        'imported_member': call('let', {'module': call('import', 'std:math')}, ref('module.member')),
        'computed_member': call('let', {'record': call('if', True, {'member': 1}, {})}, ref('record.member')),
        'builtin_values': [ref('integer'), call('add', 1, 2), call('list_of', ref('string'))],
        'literal_references': {'!literal': [ref('missing'), call('missing_callback'), {'!literal': ref('also_missing')}]},
    }
    for name, source in possible.items():
        code, report = static_report(ctx, json.dumps(source))
        assert code == 0 and report['diagnostics'] == [], (name, report)
    for source, path in ((ref('add'), '/'), (ref('absent'), '/'),
                         (call(ref('add'), 1, 2), '/!call/0'), (call('missing_callback'), '/!call/0')):
        code, report = static_report(ctx, json.dumps(source))
        assert code == 1 and any(item['kind'] == 'unbound' and path_of(item) == path
                                 for item in report['diagnostics']), report


def verify_dotted_bindings(ctx):
    """Exact dotted names win before namespace splitting in callable analysis."""
    def call(actor, *args):
        return {'!call': [actor, *args]}

    integer = call('fn', [['n', 'integer']], call('add', {'!ref': 'n'}, 1), 'integer')
    text = call('fn', [['n', 'integer']], 'namespace', 'string')
    bindings = {'api.run': integer, 'api': {'run': text}}
    for nested in (False, True):
        for annotation, valid in (('integer', True), ('string', False)):
            body = call('let', {'produce': call('fn', [], call('api.run', 42), annotation)}, call('produce'))
            source = call('let', bindings, call('let', {'api': {'run': text}}, body) if nested else body)
            code, report = static_report(ctx, json.dumps(source))
            if valid:
                assert code == 0 and report['diagnostics'] == [], (nested, report)
                process = ctx.helix('run', '-', stdin=json.dumps(source))
                assert process.returncode == 0 and yaml.safe_load(process.stdout)['root'] == 43, process
            else:
                assert code == 1 and any(item['kind'] == 'type' for item in report['diagnostics']), (nested, report)

    signature = call('function_of', ['integer'], 'integer')
    function = call('fn', [['api.run', signature]], call('api.run', 42), 'integer')
    source = call('let', {'api': {'run': text}, 'invoke': function}, call('invoke', integer))
    code, report = static_report(ctx, json.dumps(source))
    assert code == 0 and report['diagnostics'] == [], report
    process = ctx.helix('run', '-', stdin=json.dumps(source))
    assert process.returncode == 0 and yaml.safe_load(process.stdout)['root'] == 43, process

    # A signature on the root parameter says nothing about an accessed member.
    source = call('fn', [['callback', signature]], call('callback.member', 'unknown member input'), 'string')
    code, report = static_report(ctx, json.dumps(source))
    assert code == 0 and report['diagnostics'] == [] and report['unchecked'], report


def verify_imported_signatures(ctx):
    """Check links imports without running them: calls into a module meet its declared
    signatures, while the module's own findings stay with checking that module."""
    def call(actor, *args):
        return {'!call': [actor, *args]}

    std = call('let', {'l': call('import', 'std:list')}, call('l.drop', [1], 'x'))
    code, report = static_report(ctx, json.dumps(std))
    assert code == 1 and [(d['kind'], path_of(d)) for d in report['diagnostics']] == [('type', '/!call/2/!call/2')], report
    process = ctx.helix('run', '-', stdin=json.dumps(std))
    assert process.returncode == 1 and yaml.safe_load(process.stdout)['error']['kind'] == 'type', process
    good = call('let', {'l': call('import', 'std:list')}, call('l.drop', [1, 2], 1))
    code, report = static_report(ctx, json.dumps(good))
    assert code == 0 and report['diagnostics'] == [], report

    # A file-relative module: its signature types the caller's member reference and call,
    # and its own mistake is reported where it is written, not where it is imported.
    directory = ctx.root / 'runtime' / 'static-imports'
    directory.mkdir(parents=True, exist_ok=True)
    (directory / 'helper.yaml').write_text(json.dumps({
        'twice': call('fn', [['n', 'integer']], call('mul', {'!ref': 'n'}, 2), 'integer'),
        'broken': call('fn', [], call('add', 1, 'one')),
        'limit': 3}))
    (directory / 'main.yaml').write_text(json.dumps(call('let', {'h': call('import', './helper.yaml')},
        [call('h.twice', 'two'), call('concat', {'!ref': 'h.limit'}, 'x')])))
    result = ctx.helix('check', str((directory / 'main.yaml').relative_to(ctx.root)))
    report = yaml.safe_load(result.stdout)
    assert result.returncode == 1 and [path_of(d) for d in report['diagnostics']] == ['/!call/2/0/!call/1', '/!call/2/1/!call/1'], report
    assert all('file' not in d for d in report['diagnostics'] + report['unchecked']), report
    result = ctx.helix('check', str((directory / 'helper.yaml').relative_to(ctx.root)))
    report = yaml.safe_load(result.stdout)
    assert result.returncode == 1 and [path_of(d) for d in report['diagnostics']] == ['/broken/!call/2/!call/2'], report


def verify_polymorphic_results(ctx):
    """Builtins whose prototypes only bound their result keep the operand types they combine.
    Each definite mismatch is confirmed by running the program, which fails at the same `expect`."""
    def call(actor, *args):
        return {'!call': [actor, *args]}

    def first(xs):
        return call('get', xs, 0)

    callback = call('fn', [['acc', 'integer'], 'x'], call('add', {'!ref': 'acc'}, 1))
    cases = {
        'concat_lists': (first(call('concat', [1], [2, 3])), 'integer'),
        'concat_strings': (call('concat', 'a', 'b'), 'string'),
        'slice_list': (first(call('slice', [1, 2], 0, 1)), 'integer'),
        'slice_string': (call('slice', 'abc', 0, 1), 'string'),
        'append': (first(call('append', [1], 2)), 'integer'),
        'list': (first(call('list', 1, 2)), 'integer'),
        'finally': (call('finally', 1, 'cleanup'), 'integer'),
        'try': (call('try', 1, call('fn', ['error'], 2)), 'integer'),
        'fold': (call('fold', callback, 0, [1, 2]), 'integer'),
        'until': (call('until', call('fn', [['n', 'integer']], call('ge', {'!ref': 'n'}, 3)), call('fn', [['n', 'integer']], call('add', {'!ref': 'n'}, 1)), 0), 'integer'),
        'call': (call('call', call('fn', [], 1)), 'integer'),
    }
    for name, (expression, declared) in cases.items():
        wrong = 'boolean'
        source = json.dumps(call('expect', expression, wrong))
        code, report = static_report(ctx, source)
        assert code == 1 and [(d['kind'], path_of(d)) for d in report['diagnostics']] == [('type', '/!call/1')], (name, report)
        process = ctx.helix('run', '-', stdin=source)
        assert process.returncode == 1 and yaml.safe_load(process.stdout)['error']['kind'] == 'type', (name, process)
        source = json.dumps(call('expect', expression, declared))
        code, report = static_report(ctx, source)
        assert code == 0 and report['diagnostics'] == [] and report['unchecked'] == [], (name, report)
        assert ctx.helix('run', '-', stdin=source).returncode == 0, name


def verify_complete(ctx):
    """`check --complete` keeps the plain report but fails while any obligation is unproved;
    a definite error still reports `error`, and a fully checked program passes."""
    def complete(source):
        result = ctx.helix('check', '--complete', '-', stdin=source)
        return result.returncode, yaml.safe_load(result.stdout)

    possible = json.dumps({'!call': ['fn', [['xs', 'list']],
                                     {'!call': ['expect', {'!call': ['get', {'!ref': 'xs'}, 0]}, 'integer']}]})
    code, plain = static_report(ctx, possible)
    assert code == 0 and plain['status'] == 'ok' and len(plain['unchecked']) == 1, plain
    code, report = complete(possible)
    assert code == 1 and report['mode'] == 'static-complete' and report['status'] == 'incomplete', report
    assert report['unchecked'] == plain['unchecked'] and report['diagnostics'] == [], report
    code, report = complete(json.dumps({'!call': ['expect', 1, 'string']}))
    assert code == 1 and report['status'] == 'error' and report['diagnostics'], report
    code, report = complete(json.dumps({'!call': ['expect', 1, 'integer']}))
    assert code == 0 and report['status'] == 'ok' and report['unchecked'] == [], report
    # A call creates an obligation even when nothing types its callee: an unannotated
    # parameter's arguments are unchecked, so --complete cannot pass over them.
    for callee in (None, 'function'):
        param = ['f', callee] if callee else 'f'
        apply = json.dumps({'!call': ['fn', [param], {'!call': ['f', 1]}]})
        code, report = complete(apply)
        assert code == 1 and report['status'] == 'incomplete', report
        assert [path_of(item) for item in report['unchecked']] == ['/!call/2'], report
    typed = json.dumps({'!call': ['fn', [['f', {'!call': ['function_of', ['integer'], 'integer']}]],
                                  {'!call': ['f', 1]}, 'integer']})
    code, report = complete(typed)
    assert code == 0 and report['status'] == 'ok', report
    # Forms that invoke a function operand check it like a call: an unknown signature is an
    # obligation, a known one checks the values the form passes it. An unknown `until` step
    # also leaves the state its predicate receives unknown.
    def function_of(params, result):
        return {'!call': ['function_of', params, result]}
    xs = {'!ref': 'xs'}
    f = {'!ref': 'f'}
    forms = [(['call', f, 1], function_of(['integer'], 'integer'), ['/!call/2']),
             (['fold', f, 0, xs], function_of(['integer', 'integer'], 'integer'), ['/!call/2/!call/1']),
             (['until', {'!call': ['fn', [['x', 'integer']], True, 'boolean']}, f, 0],
              function_of(['integer'], 'integer'), ['/!call/2/!call/1', '/!call/2/!call/2']),
             (['try', 1, f], function_of(['map'], 'integer'), ['/!call/2/!call/2'])]
    for form, signature, paths in forms:
        for callee, expected in ((None, paths), (signature, [])):
            program = json.dumps({'!call': ['fn', [['xs', {'!call': ['list_of', 'integer']}], ['f', callee] if callee else 'f'],
                                            {'!call': form}]})
            code, report = complete(program)
            assert [path_of(item) for item in report['unchecked']] == expected and not report['diagnostics'], (form, report)
            assert code == (1 if expected else 0), (form, report)
    # `cond` tests are booleans like `if`'s; a machine's function takes no arguments; a
    # refinement predicate answers a boolean.
    unary = {'!call': ['fn', [['x', 'integer']], {'!ref': 'x'}, 'integer']}
    for form, paths in ((['cond', {'!ref': 'x'}, 1, 2], ['/!call/2/!call/1']), (['cond', True, 1, 2], []),
                        (['vm', unary], ['/!call/2/!call/1']), (['vm', {'!call': ['fn', [], 1]}], []),
                        (['refine', 'integer', unary], ['/!call/2/!call/2'] * 2),
                        (['refine', 'integer', {'!call': ['fn', ['n'], True]}], [])):
        code, report = complete(json.dumps({'!call': ['fn', ['x'], {'!call': form}]}))
        assert [path_of(item) for item in report['unchecked']] == paths and not report['diagnostics'], (form, report)
    code, report = complete(json.dumps({'!call': ['cond', 1, 1, 2]}))
    assert code == 1 and [path_of(item) for item in report['diagnostics']] == ['/!call/1'], report
    mismatched = json.dumps({'!call': ['fn', [['f', function_of(['integer'], 'integer')]], {'!call': ['call', f, 'x']}]})
    code, report = complete(mismatched)
    assert code == 1 and report['status'] == 'error', report
    assert [path_of(item) for item in report['diagnostics']] == ['/!call/2/!call/2'], report
    # Ordering compares two numbers or two strings: each operand fitting alone is not enough.
    either = ['x', {'!call': ['union', 'integer', 'string']}]
    for program, code_, diagnostics, unchecked in (
            ({'!call': ['lt', 'a', 1]}, 1, ['/'], []),
            ({'!call': ['ge', 1.5, 1]}, 0, [], []),
            ({'!call': ['gt', 'a', 'b']}, 0, [], []),
            ({'!call': ['fn', [either], {'!call': ['le', {'!ref': 'x'}, 1]}]}, 1, [], ['/!call/2'])):
        code, report = complete(json.dumps(program))
        assert code == code_ and [path_of(item) for item in report['diagnostics']] == diagnostics, (program, report)
        assert [path_of(item) for item in report['unchecked']] == unchecked, (program, report)


def verify_record_boundaries(ctx):
    """Closed records expose definite field errors without treating uncertainty as failure."""
    def call(actor, *args):
        return {'!call': [actor, *args]}

    def fn(params, body, result):
        return call('fn', params, body, result)

    def record(**fields):
        return call('record', *(item for pair in fields.items() for item in pair))

    row = {'!ref': 'row'}
    key = {'!ref': 'key'}
    incompatible = [
        ('required_field', fn([['row', record(x='integer')]], row, record(x='string'))),
        ('required_missing', fn([['row', record()]], row, record(x='integer'))),
        ('required_extra', fn([['row', record(x='integer')]], row, record())),
    ]
    for name, source in incompatible:
        code, report = static_report(ctx, json.dumps(source))
        assert code == 1 and any(item['kind'] == 'type' and path_of(item) == '/!call/2'
                                 for item in report['diagnostics']), (name, report)

    source = fn([['row', 'map'], ['key', 'string']],
                {'bad': 'wrong', 'unknown': call('get', row, key)},
                record(bad='integer', unknown='any'))
    code, report = static_report(ctx, json.dumps(source))
    relevant = [item for item in report['diagnostics']
                if item['kind'] == 'type' and path_of(item) == '/!call/2/bad']
    assert code == 1 and relevant, ('unknown sibling must not hide bad field', report)
    assert all(item['line'] > 0 and item['column'] > 0 for item in relevant), relevant

    # Each witness inhabits the overlap or supplies a value the checker cannot know.
    # The literal case also guards against interpreting data as a malformed add call.
    literal_data = {'bad': {'!call': ['add', 1]}}
    possible = [
        ('optional_overlap', fn([['row', record(x=call('optional', 'integer'))]],
                                row, record(x=call('optional', 'string'))), [{}], {}, True),
        ('optional_extra', fn([['row', record(x=call('optional', 'integer'))]],
                              row, record()), [{}], {}, True),
        ('unknown_get_key', fn([['key', 'string']], call('get', {'x': 1}, key), 'integer'),
         ['x'], 1, True),
        ('unknown_set_key', fn([['key', 'string'], ['value', 'any']],
                              call('set', {'x': 1}, key, {'!ref': 'value'}), record(x='integer')),
         ['x', 1], {'x': 1}, True),
        ('literal_boundary', fn([], {'!literal': literal_data}, record(bad='map')),
         [], literal_data, True),
        ('with_field', fn([], {'x': 1, 'y': 'ok'},
                          call('with_field', record(x='integer'), 'y', 'string')),
         [], {'x': 1, 'y': 'ok'}, False),
        ('secret_shape', fn([], {'type': 'secret', 'ref': 'credentials/test'}, 'secret'),
         [], {'type': 'secret', 'ref': 'credentials/test'}, True),
    ]
    for name, function, arguments, expected, uncertain in possible:
        code, report = static_report(ctx, json.dumps(function))
        assert code == 0 and report['diagnostics'] == [], (name, report)
        assert bool(report['unchecked']) == uncertain, (name, report)
        source = call('let', {'produce': function}, call('produce', *arguments))
        process = ctx.helix('run', '-', stdin=json.dumps(source))
        assert process.returncode == 0 and yaml.safe_load(process.stdout)['root'] == expected, (name, process)


def verify_annotation_bounds(ctx):
    """Aliases preserve ordinary proofs; cycles and oversized expansions stay unproved."""
    def call(actor, *args):
        return {'!call': [actor, *args]}

    def ref(name):
        return {'!ref': name}

    def annotated(aliases, annotation, *, identity=False):
        params = [['value', annotation]] if identity else []
        body = ref('value') if identity else 1
        return {**aliases, 'produce': call('fn', params, body, annotation)}

    # Bare strings are data; only explicit references follow lexical aliases.
    for name, annotation, body in [('literal_primitive', 'integer', 1),
                                   ('reference_primitive', ref('integer'), 'ok')]:
        source = {'integer': 'string', 'produce': call('fn', [], body, annotation),
                  'answer': call('produce')}
        code, report = static_report(ctx, json.dumps(source))
        assert code == 0 and report['diagnostics'] == [] and report['unchecked'] == [], (name, report)
        result = ctx.helix('run', '-', stdin=json.dumps(source))
        assert result.returncode == 0 and yaml.safe_load(result.stdout)['root']['answer'] == body, (name, result)
    source = annotated({'Alias': 'integer'}, 'Alias')
    code, report = static_report(ctx, json.dumps(source))
    assert code == 1 and any(path_of(item) == '/produce/!call/3' and
        'invalid type declaration' in item['message'] for item in report['diagnostics']), report

    aliases = {'alias0': 'integer'}
    aliases.update({f'alias{i}': ref(f'alias{i - 1}') for i in range(1, 80)})
    proved = [('long_alias_chain', annotated(aliases, ref('alias79')))]

    def shared_records(levels, leaf):
        aliases = {'shape0': leaf}
        for level in range(1, levels + 1):
            fields = [part for key in ('a', 'b', 'c', 'd')
                      for part in (key, ref(f'shape{level - 1}'))]
            aliases[f'shape{level}'] = call('record', *fields)
        return aliases, ref(f'shape{levels}')

    ordinary, annotation = shared_records(2, 'integer')
    proved.append(('shared_record_proof', annotated(ordinary, annotation, identity=True)))
    for name, source in proved:
        code, report = static_report(ctx, json.dumps(source))
        assert code == 0 and report['diagnostics'] == [] and report['unchecked'] == [], (name, report)

    large_shape, annotation = shared_records(6, 'integer')
    # 4**4 copies of a 4096-byte literal exceed the expanded string budget,
    # while the descriptor node count and original source remain small.
    large_strings, string_annotation = shared_records(4, call('literal', 'x' * 4096))
    unproved = [
        ('alias_cycle', annotated({'a': ref('b'), 'b': ref('a')}, ref('a'))),
        ('constructor_cycle', annotated({'a': call('list_of', ref('b')), 'b': ref('a')}, ref('a'))),
        ('expanded_shape_budget', annotated(large_shape, annotation)),
        ('expanded_string_budget', annotated(large_strings, string_annotation)),
    ]
    for name, source in unproved:
        code, report = static_report(ctx, json.dumps(source))
        assert code == 0 and report['diagnostics'] == [], (name, report)
        # Analysis-budget exhaustion is a distinct outcome from an unsupported form.
        kind, text = ('exhausted', 'budget') if name.endswith('_budget') else ('unchecked', 'outside the supported')
        assert any(path_of(item) == '/produce/!call/3' and item['kind'] == kind and text in item['message']
                   for item in report['unchecked']), (name, report)


def verify_unannotated_inference(ctx):
    """An unannotated result is inferred from the body; inference never replaces a declaration."""
    def call(actor, *args):
        return {'!call': [actor, *args]}
    program = {'one': call('fn', [], 1), 'twice': call('fn', [['x', 'integer']], call('add', {'!ref': 'x'}, 1))}
    wrong = {**program, 'bad': call('fn', [], call('one'), 'string'), 'bad2': call('fn', [], call('twice', 1), 'string')}
    code, report = static_report(ctx, json.dumps(wrong))
    assert code == 1 and {path_of(d) for d in report['diagnostics']} == {'/bad/!call/2', '/bad2/!call/2'}, report
    code, report = static_report(ctx, json.dumps({**program, 'ok': call('fn', [], call('one'), 'integer')}))
    assert code == 0 and report['diagnostics'] == [], report


def verify_computed_heads(ctx):
    """Computed heads contain source bodies/regions, with the same literal and effect boundaries."""
    bad_function = {'!call': ['fn', [], 'wrong', 'integer']}
    examples = [
        ({'!call': [bad_function]}, '/!call/0/!call/2'),
        ({'!call': [{'!call': ['if', True, {'!call': ['fn', [], 42]}, bad_function]}]},
         '/!call/0/!call/3/!call/2'),
        ({'!call': [{'!call': ['type_time', {'!call': ['effect', 'time', None]}]}]},
         '/!call/0/!call/1'),
    ]
    for source, path in examples:
        code, report = static_report(ctx, json.dumps(source))
        assert code == 1 and any(d['kind'] == 'type' and path_of(d) == path for d in report['diagnostics']), report
    for source in (
        {'!literal': examples[0][0]},
        {'!call': [{'!call': ['fn', [], {'!call': ['div', 1, 0]}]}]},
    ):
        code, report = static_report(ctx, json.dumps(source))
        assert code == 0 and report['diagnostics'] == [] and report['unchecked'] == [], report
    # Literal data is never checked as source, but calling it is an obligation with no signature.
    code, report = static_report(ctx, json.dumps({'!call': [{'!literal': bad_function}]}))
    assert code == 0 and report['diagnostics'] == [], report
    assert [(item['kind'], path_of(item)) for item in report['unchecked']] == [('unchecked', '/')], report
    assert 'no known signature' in report['unchecked'][0]['message'], report


def verify_retired_closure(ctx):
    # Unknown heads are not assigned the retired builtin's arity or binding rules.
    code, report = static_report(ctx, json.dumps({'!call': ['closure']}))
    assert code == 1 and [item['kind'] for item in report['diagnostics']] == ['unbound'], report
    assert path_of(report['diagnostics'][0]) == '/!call/0', report
    source = {'!call': ['let', {
        'closure': {'!call': ['fn', [['value', 'integer']], {'!ref': 'value'}, 'integer']},
    }, {'!call': ['closure', 'wrong']}]}
    code, report = static_report(ctx, json.dumps(source))
    assert code == 1 and any(item['kind'] == 'type' and path_of(item) == '/!call/2/!call/1'
                             for item in report['diagnostics']), report


def verify_numeric_enum_overlap(ctx):
    """Equal numeric representations overlap, without proving every value fits."""
    def call(actor, *args):
        return {'!call': [actor, *args]}

    def fn(params, body, result):
        return call('fn', params, body, result)

    literal = lambda value: call('literal', value)
    examples = [
        ('float_return_integer_literal', 1.0, literal(1)),
        ('integer_return_float_literal', 1, literal(1.0)),
        ('float_return_mixed_enum', 1.0, call('enum', 1, 'ok')),
        ('fractional_return', 1.5, literal(1.5)),
    ]
    sources = [(name, call('let', {'produce': fn([], value, annotation)}, call('produce')), value)
               for name, value, annotation in examples]
    sources.append(('enum_argument_to_float', call('let', {
        'consume': fn([['x', 'float']], {'!ref': 'x'}, 'float'),
        'produce': fn([['x', literal(1)]], call('consume', {'!ref': 'x'}), 'float'),
    }, call('produce', 1.0)), 1.0))
    for name, source, expected in sources:
        text = json.dumps(source)
        code, report = static_report(ctx, text)
        assert code == 0 and report['diagnostics'] == [], (name, report)
        assert any('may not be' in item['message'] for item in report['unchecked']), (name, report)
        # An actual accepted execution witnesses overlap independently of static inference.
        process = ctx.helix('run', '-', stdin=text)
        assert process.returncode == 0 and yaml.safe_load(process.stdout)['root'] == expected, (name, process)

    # Keep definite mismatches loud: equality does not coerce strings or rounded integers.
    for value, annotation in [('1', literal(1)), (1, literal(1.5)),
                              (9007199254740992.0, literal(9007199254740993))]:
        source = fn([], value, annotation)
        code, report = static_report(ctx, json.dumps(source))
        assert code == 1 and any(item['kind'] == 'type' for item in report['diagnostics']), report


def verify_format(ctx):
    compact = ctx.helix('fmt', '-', stdin='sum: {"!call": [fold, {"!ref": combine}, 0, {"!ref": xs}]}')
    assert compact.returncode == 0 and compact.stdout == 'sum: !call [fold, !ref combine, 0, !ref xs]\n', compact
    structured = 'double: !call [fn, [x], !call [mul, !ref x, 2]]'
    expected = ('double: !call\n  - fn\n  - [x]\n'
                '  - !call [mul, !ref x, 2]\n')
    result = ctx.helix('fmt', '-', stdin=structured)
    assert (result.returncode, result.stdout) == (0, expected), result
    # Structural forms must remain visible through enclosing calls and data.
    for actor in ('fn', 'let', 'if', 'try', 'until'):
        source = json.dumps({'outer': {'!call': ['wrap', {'!call': [actor, [], 1, 2]}]}})
        result = ctx.helix('fmt', '-', stdin=source)
        assert result.returncode == 0 and f'- {actor}\n' in result.stdout, result
        # The runtime formatter checks complete normalized graph equality.
        again = ctx.helix('fmt', '-', stdin=result.stdout)
        assert (again.returncode, again.stdout) == (0, result.stdout), again
    # Long ordinary collections also break into entries rather than wrapped flow.
    source = json.dumps({'items': [f'item_{index:02d}' for index in range(20)]})
    result = ctx.helix('fmt', '-', stdin=source)
    assert result.returncode == 0 and 'items:\n  - item_00\n' in result.stdout, result
    assert yaml.safe_load(result.stdout) == json.loads(source), result
    annotated = '# header\nsum: !call [add, 1, 2] # arithmetic\ntext: |\n  # literal content\n'
    result = ctx.helix('fmt', '-', stdin=annotated)
    retained = result.stdout
    assert retained.startswith('# header\n') and 'sum: !call [add, 1, 2] # arithmetic\n' in retained, retained
    assert 'text: "# literal content\\n"\n' in retained, retained
    again = ctx.helix('fmt', '-', stdin=retained)
    assert (again.returncode, again.stdout) == (0, retained), again
    for path in sorted((ctx.root / 'std').rglob('*.yaml')):
        source = path.read_text()
        result = ctx.helix('fmt', '-', stdin=source)
        assert result.returncode == 0, (path, result)
        assert result.stdout == source, (f"{path} is not canonical; rewrite it with `./manage.py runtime fmt`:\n"
                                         + ''.join(difflib.unified_diff(source.splitlines(True), result.stdout.splitlines(True),
                                                                        'current', 'canonical')))
    # Every parsable golden source must format to an idempotent source document.
    # The implementation independently compares the complete source graphs before emitting.
    for case in sorted((ctx.root / 'tests/cases').glob('*.yaml')):
        if case.name.endswith('.expected.yaml'):
            continue
        formatted = ctx.helix('fmt', '-', stdin=case.read_text())
        if formatted.returncode:
            # Invalid parser fixtures are expected to fail formatting as well.
            checked = ctx.helix('check', '-', stdin=case.read_text())
            diagnostics = yaml.safe_load(checked.stdout)['diagnostics']
            assert diagnostics and diagnostics[0]['kind'] in ('parse', 'limit'), (case.name, formatted)
            continue
        again = ctx.helix('fmt', '-', stdin=formatted.stdout)
        assert (again.returncode, again.stdout) == (0, formatted.stdout), (case.name, again)
    source = (ctx.root / 'tests/cases/tooling_source.yaml').read_text()
    formatted = ctx.helix('fmt', '-', stdin=source)
    assert formatted.returncode == 0, formatted
    original = yaml.safe_load(ctx.helix('run', '-', stdin=source).stdout)
    after = yaml.safe_load(ctx.helix('run', '-', stdin=formatted.stdout).stdout)
    assert original['status'] == after['status'] == 'finished' and original['root'] == after['root'], (original, after)


# Files whose purpose is the map representation itself, or recorded external evidence.
MAP_SPELLING = {'tests/cases/yaml_model.yaml', 'CHANGELOG.md'}
MAP_SPELLING_DIRS = ('benchmarks/agent/evidence/', 'runtime/', 'target/')


# Both spellings select syntax as singleton maps: the tag's `!call` and the JSON-source alias `$call`.
RESERVED_MAP_KEYS = tuple(f'{prefix}{name}' for prefix in '!$' for name in ('call', 'ref', 'literal'))


def map_spellings(source):
    """Lines where YAML source writes a `{$call: ...}`-style singleton map outside `!literal`.

    Tags are the only written source syntax; the map is their normalized representation.
    """
    found = []

    def visit(node, literal):
        literal = literal or node.tag == '!literal'
        if isinstance(node, yaml.MappingNode):
            keys = [key.value for key, _ in node.value if isinstance(key, yaml.ScalarNode)]
            if not literal and len(keys) == 1 and keys[0] in RESERVED_MAP_KEYS:
                found.append(node.start_mark.line + 1)
            for key, value in node.value:
                visit(value, literal)
        elif isinstance(node, yaml.SequenceNode):
            for value in node.value:
                visit(value, literal)

    for document in yaml.compose_all(source):
        if document is not None:
            visit(document, False)
    return found


def verify_source_spelling(ctx):
    """Written YAML sources and manual examples use tags, never the map representation."""
    tracked = subprocess.run(['git', 'ls-files', '*.yaml', '*.md'], cwd=ctx.root,
                             capture_output=True, text=True, check=True).stdout.split()
    errors = []
    for name in tracked:
        if name in MAP_SPELLING or name.startswith(MAP_SPELLING_DIRS) or name.endswith('.expected.yaml'):
            continue
        text = (ctx.root / name).read_text()
        blocks = ([(0, text)] if name.endswith('.yaml') else
                  [(text.count('\n', 0, m.start(1)), m[1])
                   for m in re.finditer(r'^```ya?ml\n(.*?)^```', text, re.M | re.S)])
        for offset, block in blocks:
            try:
                errors.extend(f'{name}:{offset + line}' for line in map_spellings(block))
            except yaml.YAMLError:
                continue  # Malformed fixtures and illustrative fragments are not source.
    assert not errors, 'write !call/!ref/!literal tags, not map spelling: ' + ', '.join(errors)
    assert map_spellings('a: {$call: [add, 1, 2]}\nb: !literal {$ref: x}\nc: !call [f, {"!ref": y}]\nd: !call [f, {"$ref": y}]') == [1, 3, 4]


def frame(message):
    body = json.dumps({'jsonrpc': '2.0', **message}, ensure_ascii=False).encode()
    return f'Content-Length: {len(body)}\r\n\r\n'.encode() + body


def messages(data):
    result = []
    while data:
        header, data = data.split(b'\r\n\r\n', 1)
        length = int(header.split(b':', 1)[1])
        body, data = data[:length], data[length:]
        assert len(body) == length
        result.append(json.loads(body))
    return result


def verify_lsp(ctx):
    uri = 'file:///unread/helix.yaml'
    request = [
        {'id': 0, 'method': 'textDocument/formatting'},
        {'id': 1, 'method': 'initialize', 'params': {}},
        {'method': 'initialized', 'params': {}},
        {'method': 'textDocument/didOpen', 'params': {'textDocument': {'uri': uri, 'version': 1, 'text': '{"😀": {"!call": ["add", 1]}}'}}},
        {'method': 'textDocument/didChange', 'params': {'textDocument': {'uri': uri, 'version': 2}, 'contentChanges': [{'text': '{"!call": ["add", 20, 22]}'}]}},
        {'id': 2, 'method': 'textDocument/formatting', 'params': {'textDocument': {'uri': uri}, 'options': {}}},
        {'id': 3, 'method': 'unknown'},
        {'method': 'textDocument/didClose', 'params': {'textDocument': {'uri': uri}}},
        {'id': 4, 'method': 'shutdown'},
        {'method': 'exit'},
    ]
    result = subprocess.run([str(ctx.binary), 'lsp'], input=b''.join(map(frame, request)), capture_output=True, cwd=ctx.root, timeout=ctx.timeout)
    assert result.returncode == 0 and not result.stderr, result
    replies = messages(result.stdout)
    assert replies[0]['error']['code'] == -32002, replies
    assert replies[1]['result']['capabilities']['textDocumentSync']['change'] == 1, replies
    diagnostic = replies[2]['params']['diagnostics'][0]
    assert diagnostic['code'] == 'arity' and diagnostic['range']['start']['character'] == 7, diagnostic
    assert replies[3]['params']['diagnostics'] == [], replies
    formatted = replies[4]['result'][0]['newText']
    assert ctx.helix('exec', formatted).stdout == '42\n', formatted
    assert replies[5]['error']['code'] == -32601, replies
    assert replies[6]['params']['diagnostics'] == [] and replies[7]['result'] is None, replies
    request = [
        {'id': 1, 'method': 'initialize', 'params': {}},
        {'method': 'textDocument/didOpen', 'params': {'textDocument': {
            'uri': uri, 'version': 1, 'text': 'counter: 3\ny: !call [add, !ref countr, 1]'}}},
        {'id': 2, 'method': 'shutdown'},
        {'method': 'exit'},
    ]
    result = subprocess.run([str(ctx.binary), 'lsp'], input=b''.join(map(frame, request)),
                            capture_output=True, cwd=ctx.root, timeout=ctx.timeout)
    assert result.returncode == 0 and not result.stderr, result
    replies = messages(result.stdout)
    diagnostic = replies[1]['params']['diagnostics'][0]
    # LSP has no hint field, so the correction follows the message.
    assert diagnostic['code'] == 'unbound' and diagnostic['message'] == 'unbound symbol `countr`\nhint: did you mean `counter`?', diagnostic
    assert diagnostic['range']['start'] == {'line': 1, 'character': 20}, diagnostic
    for bad in (b'Content-Length: 99999999\r\n\r\n', b'Content-Length: 3\r\n\r\nxx', b'Content-Length: 1\r\n\r\nx'):
        result = subprocess.run([str(ctx.binary), 'lsp'], input=bad, capture_output=True, cwd=ctx.root, timeout=ctx.timeout)
        assert result.returncode != 0 and not result.stdout, result
