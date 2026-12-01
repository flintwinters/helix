"""Inject damaged reviews independently of the Helix transformation policy."""
import copy
import json

import yaml


def verify(h):
    module = '''
!call
  - let
  - m: !call [import, tests/programs/transform_migration.yaml]
    x: !call [import, "std:transform"]
    base: !call [m.checkpoint, [1, 2, 3, 4], 2, 2]
  - EXPRESSION
'''
    proposed = module.replace('EXPRESSION', '!call [x.propose, !ref m.contract, !ref base, 3, !ref m.change]')
    result = h.helix('run', '-', stdin=proposed)
    assert result.returncode == 0, result
    review = yaml.safe_load(result.stdout)['root']
    assert review['status'] == 'accepted', review
    for mutation in ('candidate', 'status', 'encoding'):
        damaged = copy.deepcopy(review)
        if mutation == 'candidate':
            damaged['binding']['after']['completed'][0] = 99
        elif mutation == 'status':
            damaged['status'] = 'rejected'
        else:
            damaged['encoding'] += 'corrupt'
        expression = '!call [x.apply, !ref m.contract, !ref base, 3, !literal ' + json.dumps(damaged) + ']'
        result = h.helix('run', '-', stdin=module.replace('EXPRESSION', expression))
        assert result.returncode == 0, result
        report = yaml.safe_load(result.stdout)['root']
        assert report['status'] == 'rejected' and 'value' not in report, (mutation, report)
