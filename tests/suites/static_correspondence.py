"""Exercise source-local type conclusions against independently observed execution.

These bounded cases are counterexample searches, not a proof of the analyzer.
"""
import json

import yaml

from tests.suites.contracts import checked


def call(name, *args):
    return {"!call": [name, *args]}


def ref(name):
    return {"!ref": name}


def verify(h):
    # Each expected result is calculated in the host, independently of Helix's
    # type membership operation. Include both representations of numeric equality.
    cases = []
    for value in [-7, -1, 0, 1, 7]:
        cases.append(("integer", "integer", call("add", ref("x"), 3), value, value + 3))
        cases.append(("integer", "boolean", call("lt", ref("x"), 0), value, value < 0))
    for value in [-1.5, -0.0, 0.0, 1.0, 2.5]:
        cases.append(("float", "float", call("mul", ref("x"), 2.0), value, value * 2))
    for value in [False, True]:
        cases.append(("boolean", "integer", call("if", ref("x"), 1, 2), value, 1 if value else 2))
    for input_type, result_type, body, argument, expected in cases:
        source = {"f": call("fn", [["x", ref(input_type)]], body, ref(result_type)),
                  "result": call("f", argument)}
        text = json.dumps(source)
        analysis = h.helix("check", "-", stdin=text)
        report = yaml.safe_load(analysis.stdout)
        assert analysis.returncode == 0 and not report["diagnostics"] and not report["unchecked"], (source, report)
        reflected = h.helix("exec", "--json", json.dumps(call("source_parse", text)))
        assert reflected.returncode == 0, reflected
        functions = [node for node in json.loads(reflected.stdout)["nodes"] if node["kind"] == "function"]
        assert len(functions) == 1, functions
        inferred = functions[0]["types"]["inferred_result"]
        assert inferred is not None, (source, functions)
        result = checked(h, text)["result"]
        assert type(result) is type(expected) and result == expected, (source, result, expected)
        for evidence in (result_type, inferred):
            membership = checked(h, json.dumps(call("is", {"!literal": result}, {"!literal": evidence})))
            assert membership is True, (source, evidence, result)
    # Structural inference must agree with execution for closed and optional records.
    required = call("record", "x", ref("integer"))
    optional = call("record", "x", call("optional", ref("integer")))
    defaulted = call("record", "x", call("default", ref("integer"), 7))
    record_cases = [
        (required, {"x": 3}, {"x": call("get", ref("r"), "x")}, {"x": 3}),
        (optional, {}, {"x": 7}, {"x": 7}),
        (optional, {"x": 4}, {"x": 7}, {"x": 7}),
        (defaulted, {}, {"x": 7}, {"x": 7}),
        (defaulted, {"x": 9}, {"x": 7}, {"x": 7}),
    ]
    for argument_type, argument, body, expected in record_cases:
        source = {"f": call("fn", [["r", argument_type]], body, required), "result": call("f", argument)}
        text = json.dumps(source)
        analysis = h.helix("check", "-", stdin=text)
        report = yaml.safe_load(analysis.stdout)
        assert analysis.returncode == 0 and not report["diagnostics"], (source, report)
        # Default declarations themselves have a documented runtime-validation obligation.
        if argument_type != defaulted:
            assert not report["unchecked"], (source, report)
        reflected = h.helix("exec", "--json", json.dumps(call("source_parse", text)))
        assert reflected.returncode == 0, reflected
        inferred = next(node["types"]["inferred_result"] for node in json.loads(reflected.stdout)["nodes"] if node["kind"] == "function")
        assert inferred is not None, source
        actual = checked(h, text)["result"]
        assert actual == expected, (source, actual, expected)
        assert checked(h, json.dumps(call("is", {"!literal": actual}, {"!literal": inferred}))) is True, (source, inferred, actual)
    # Captured refinement predicates remain runtime obligations, not invented static proofs.
    predicate = call("fn", ["value"], call("ge", ref("value"), ref("threshold")))
    bindings = {"threshold": 3, "bounded": call("refine", ref("integer"), predicate),
                "f": call("fn", [["x", ref("bounded")]], ref("x"), ref("integer"))}
    for argument, succeeds in [(3, True), (4, True), (2, False)]:
        source = json.dumps(call("let", bindings, call("f", argument)))
        analysis = h.helix("check", "-", stdin=source)
        report = yaml.safe_load(analysis.stdout)
        assert report["unchecked"], (source, report)
        result = h.helix("run", "-", stdin=source)
        state = yaml.safe_load(result.stdout)
        if succeeds:
            assert result.returncode == 0 and state["root"] == argument, state
        else:
            assert result.returncode == 1 and state["error"]["kind"] == "type", state
    print(f"static/runtime correspondence: {len(cases)} scalar, {len(record_cases)} record and 3 captured-predicate executions")
