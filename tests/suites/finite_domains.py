"""Independent observations of exhaustive finite-domain test composition."""
import itertools
import json

import yaml

from tests.suites.contracts import checked, literal_meaning


def call(actor, *args):
    return {"!call": [actor, *args]}


def ref(name):
    return {"!ref": name}


def program(expression):
    return json.dumps(call("let", {"t": call("import", "std:test")}, expression))


def verify(h):
    cases = [
        ("never", []), ("null", [None]), ("boolean", [False, True]),
        ({"type": "literal", "value": "ready"}, ["ready"]),
        ({"type": "literal", "value": None}, [None]),
        ({"type": "literal", "value": False}, [False]),
        ({"type": "enum", "values": ["a", "b"]}, ["a", "b"]),
        ({"type": "tuple", "of": []}, [[]]),
        ({"type": "tuple", "of": ["boolean", {"type": "enum", "values": ["a", "b"]}]},
         [list(row) for row in itertools.product([False, True], ["a", "b"])]),
        ({"type": "tuple", "of": ["never", "boolean"]}, []),
        ({"type": "tuple", "of": ["boolean", {"type": "tuple", "of": ["null", "boolean"]}]},
         [[a, [None, b]] for a, b in itertools.product([False, True], repeat=2)]),
        ({"type": "enum", "values": [None, False, True]}, [None, False, True]),
    ]
    for descriptor, expected in cases:
        source = program(call("t.finite_values", {"!literal": descriptor}))
        found = checked(h, source)
        assert literal_meaning(found) == literal_meaning(expected), (descriptor, found, expected)
        for value in found:
            assert checked(h, json.dumps(call("is", {"!literal": value}, {"!literal": descriptor}))) is True
    invalid = ["integer", "string", {"type": "enum", "values": [1]},
               {"type": "enum", "values": [-0.0]}, {"type": "literal", "value": [1]},
               {"type": "enum", "values": []},
               {"type": "tuple", "of": ["never", {"type": "enum", "values": []}]},
               {"type": "tuple", "of": ["never", "integer"]}]
    for descriptor in invalid:
        result = h.helix("run", "-", stdin=program(call("t.finite_values", {"!literal": descriptor})))
        assert result.returncode == 1 and yaml.safe_load(result.stdout)["status"] == "error", (descriptor, result.stdout)
    # Execute a universal assertion as an ordinary composition under the purity guard.
    domain = call("t.finite_values", {"!literal": {"type": "tuple", "of": ["boolean", "boolean"]}})
    tautology = call("fn", ["bits"], call("eq", call("get", ref("bits"), 0), call("get", ref("bits"), 0)))
    checked_report = call("type_time", call("t.require_pass", call("t.property", "reflexive", domain, tautology)))
    report = checked(h, program(checked_report))
    assert report["total"] == report["passed"] == 4 and report["failed"] == 0, report
    always_false = call("fn", ["bits"], False)
    failed = checked(h, program(call("type_time", call("t.property", "false", domain, always_false))))
    assert failed["failed"] == 4 and failed["results"][0]["input"] == [False, False], failed
    nonboolean = call("fn", ["bits"], 1)
    invalid_report = checked(h, program(call("type_time", call("t.property", "nonboolean", domain, nonboolean))))
    assert invalid_report["failed"] == 4 and all(row["error"]["kind"] == "type" for row in invalid_report["results"]), invalid_report
    exploding = call("fn", ["bits"], call("div", 1, 0))
    error_report = checked(h, program(call("type_time", call("t.property", "error", domain, exploding))))
    assert error_report["failed"] == 4 and all(row["error"]["kind"] == "divide_by_zero" for row in error_report["results"]), error_report
    effect = call("fn", ["bits"], call("effect", "clock", None))
    effect_report = checked(h, program(call("type_time", call("t.property", "effect", domain, effect))))
    assert effect_report["failed"] == 4 and all(row["error"]["kind"] == "purity" for row in effect_report["results"]), effect_report
    print(f"finite domains: {len(cases)} exhaustive domains, {len(invalid)} rejected descriptors")
