"""Build the offline experiment viewer from the checked-in evidence catalog."""
import json
from pathlib import Path

import yaml


def dataset(root):
    directory = root / 'benchmarks' / 'agent'
    catalog = yaml.safe_load((directory / 'catalog.yaml').read_text())
    if catalog['schema'] != 'helix.agent-experiments.v1':
        raise ValueError('unsupported experiment catalog')
    seen = set()
    experiments = []
    for entry in catalog['experiments']:
        name = entry['report']
        if Path(name).name != name or name in seen:
            raise ValueError(f'invalid or duplicate report: {name}')
        seen.add(name)
        report = yaml.safe_load((directory / name).read_text())
        if not isinstance(report.get('summary'), dict):
            raise ValueError(f'missing summary: {name}')
        experiments.append({**entry, 'report_data': report})
    for item in catalog['improvements']:
        if item.get('evidence') and item['evidence'] not in seen:
            raise ValueError(f"unknown improvement evidence: {item['evidence']}")
    return {**catalog, 'experiments': experiments}


def render(root):
    template = (root / 'benchmarks/agent/viewer.html').read_text()
    payload = json.dumps(dataset(root), ensure_ascii=True).replace('<', '\\u003c')
    return template.replace('/* EXPERIMENT_DATA */', f'const data = {payload};')


def build(root):
    target = root / 'benchmarks/agent/index.html'
    target.write_text(render(root))
    return target
