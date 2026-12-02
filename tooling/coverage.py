"""Static-check coverage: unproved obligations per source file, without executing anything."""
from collections import Counter
from pathlib import Path

import yaml

from tooling.output import emit

DEFAULT_PATHS = ('std', 'tooling', 'tests')
REPORT = Path('runtime') / 'static' / 'coverage.yaml'


def sources(root, paths):
    """Helix source files under `paths`, excluding recorded expected outputs."""
    files = set()
    for path in (root / p for p in paths):
        candidates = path.rglob('*.yaml') if path.is_dir() else [path]
        files.update(f for f in candidates if not f.is_dir() and not f.name.endswith('.expected.yaml'))
    return sorted(files)


def measure(ctx, paths=DEFAULT_PATHS):
    """Check each source by path, so imports link as `run` links them, and keep per-kind counts.
    A file the checker cannot report on is recorded with its exit code and stderr."""
    files = []
    for source in sources(ctx.root, paths):
        relative = source.relative_to(ctx.root).as_posix()
        result = ctx.helix('check', relative)
        try:
            report = yaml.safe_load(result.stdout)
        except yaml.YAMLError:
            report = None
        if not (isinstance(report, dict) and report.get('mode') == 'static'):
            files.append({'path': relative, 'status': 'unreported', 'exit_code': result.returncode,
                          'stderr': result.stderr.strip()})
            continue
        kinds = Counter(item.get('kind') for item in report['unchecked'])
        files.append({'path': relative, 'status': report['status'], 'diagnostics': len(report['diagnostics']),
                      'unchecked': kinds.get('unchecked', 0), 'exhausted': kinds.get('exhausted', 0),
                      'report': report})
    return files


def summary(files):
    counted = [f for f in files if f['status'] != 'unreported']
    return {
        'files': len(files),
        'statuses': dict(sorted(Counter(f['status'] for f in files).items())),
        'diagnostics': sum(f['diagnostics'] for f in counted),
        'unchecked': sum(f['unchecked'] for f in counted),
        'exhausted': sum(f['exhausted'] for f in counted),
        'complete': sum(1 for f in counted if f['status'] == 'ok' and not f['unchecked'] and not f['exhausted']),
    }


def coverage(ctx, paths, output_format='text', top=10):
    """Write the complete versioned report to runtime/static/coverage.yaml and print a ranked summary.
    `error` files are counted, not failed: tests/ deliberately holds rejected programs."""
    files = measure(ctx, paths or DEFAULT_PATHS)
    totals = summary(files)
    artifact = ctx.root / REPORT
    artifact.parent.mkdir(parents=True, exist_ok=True)
    artifact.write_text(yaml.safe_dump({'version': 1, 'paths': list(paths or DEFAULT_PATHS), 'summary': totals,
                                        'files': files}, allow_unicode=True, sort_keys=False))
    ranked = sorted((f for f in files if f['status'] != 'unreported' and (f['unchecked'] or f['exhausted'])),
                    key=lambda f: (-(f['unchecked'] + f['exhausted']), f['path']))[:top]
    unreported = [f['path'] for f in files if f['status'] == 'unreported']
    if output_format == 'yaml':
        emit({'command': 'coverage', 'summary': totals, 'report': REPORT.as_posix(),
              'most_unproved': [{k: f[k] for k in ('path', 'unchecked', 'exhausted')} for f in ranked],
              'unreported': unreported})
    else:
        print(' '.join(f'{k}={v}' for k, v in totals.items() if k != 'statuses'),
              ' '.join(f'{k}={v}' for k, v in totals['statuses'].items()))
        for f in ranked:
            print(f"  {f['unchecked'] + f['exhausted']:5} {f['path']}")
        for path in unreported:
            print(f'  unreported: {path}')
        print(f'full report: {REPORT.as_posix()}; rerun one file with `check --complete FILE`')
    return int(bool(unreported))
