"""Check subtype derivations and independently inject faults into certificates."""
import copy
import itertools
import json

import yaml

from tests.suites.contracts import checked
from tests.suites.type_core import member


def call(name, *args):
    return {"!call": [name, *args]}


def literal(value):
    return {"!literal": value}


def program(expression):
    return json.dumps(call("let", {"p": call("import", "std:proof")}, expression))


def derive(h, left, right):
    return checked(h, program(call("p.derive", literal(left), literal(right))))


def verify_certificate(h, certificate, left, right):
    return checked(h, program(call("p.verify", literal(certificate), literal(left), literal(right))))


def verify(h):
    union = lambda *members: {"type": "union", "of": list(members)}
    list_of = lambda member: {"type": "list", "of": member}
    types = ["never", "any", "integer", "float", "string", "boolean", "null",
             list_of("integer"), list_of("any"), union("integer", "string"),
             union("integer", "boolean"), union("integer", "string", "boolean")]
    values = [None, False, True, 0, 0.0, 1, 1.0, "", "x", [], [0], [1.0], ["x"]]
    proven, disproved = [], 0
    for left, right in itertools.product(types, repeat=2):
        cert = derive(h, left, right)
        assert cert["version"] == 1 and cert["status"] in ("proved", "disproved", "unknown"), (left, right, cert)
        if cert["status"] == "disproved":
            # The type-core oracle, not Helix, confirms the witness separates the types.
            assert member(cert["witness"], left) and not member(cert["witness"], right), (left, right, cert)
            assert verify_certificate(h, cert, left, right), cert
            assert checked(h, json.dumps(call("subtype", literal(left), literal(right)))) is False, (left, right, cert)
            disproved += 1
            continue
        if cert["status"] != "proved":
            assert not verify_certificate(h, cert, left, right), cert
            continue
        proven.append((left, right, cert))
        assert verify_certificate(h, cert, left, right), (left, right, cert)
        assert checked(h, json.dumps(call("subtype", literal(left), literal(right)))) is True, (left, right, cert)
        # Independent, finite witnesses test the semantic implication.
        for value in values:
            observation = checked(h, json.dumps([call("is", literal(value), literal(left)), call("is", literal(value), literal(right))]))
            assert not observation[0] or observation[1], (left, right, value, cert)
    assert len(proven) >= 20, len(proven)
    left, right = "integer", union("integer", "string")
    cert = derive(h, left, right)
    assert cert["proof"]["rule"] == "union_right", cert
    mutations = []
    for key, value in [("rule", "same"), ("left", "boolean"), ("right", "any"),
                       ("choice", 1), ("choice", 0.0), ("premises", []),
                       ("premises", [cert["proof"]["premises"][0], cert["proof"]["premises"][0]])]:
        changed = copy.deepcopy(cert)
        changed["proof"][key] = value
        mutations.append(changed)
    for key, value in [("version", 1.0), ("status", "unknown"), ("extra", True)]:
        changed = copy.deepcopy(cert)
        changed[key] = value
        mutations.append(changed)
    changed = copy.deepcopy(cert)
    changed["proof"]["premises"][0]["rule"] = "bottom"
    mutations.append(changed)
    for mutation in mutations:
        assert not verify_certificate(h, mutation, left, right), mutation
    assert not verify_certificate(h, cert, "boolean", right)
    assert not verify_certificate(h, cert, left, "any")
    left_union, right_scalar = union("integer", "never"), "integer"
    conjunction = derive(h, left_union, right_scalar)
    assert conjunction["proof"]["rule"] == "union_left", conjunction
    for change in ("omit", "swap", "forge"):
        changed = copy.deepcopy(conjunction)
        premises = changed["proof"]["premises"]
        if change == "omit":
            premises.pop()
        elif change == "swap":
            premises.reverse()
        else:
            premises[1]["left"] = "integer"
        assert not verify_certificate(h, changed, left_union, right_scalar), changed
    nested_left, nested_right = list_of("integer"), list_of("any")
    nested = derive(h, nested_left, nested_right)
    assert nested["proof"]["rule"] == "list", nested
    bad_nested = copy.deepcopy(nested)
    bad_nested["proof"]["premises"][0]["right"] = "boolean"
    assert not verify_certificate(h, bad_nested, nested_left, nested_right), bad_nested
    deep_left, deep_right = "integer", "any"
    for _ in range(12):
        deep_left, deep_right = list_of(deep_left), list_of(deep_right)
    deep = derive(h, deep_left, deep_right)
    assert deep["status"] == "proved" and verify_certificate(h, deep, deep_left, deep_right), deep
    for malformed in (None, [], {}, {"version": 1, "status": "proved"},
                      {"version": 1, "status": "proved", "proof": []}):
        assert not verify_certificate(h, malformed, left, right), malformed
    unsupported = [{"type": "literal", "value": 1}, {"type": "list", "of": "integer", "extra": True}]
    for ty in unsupported:
        assert derive(h, ty, "any")["status"] == "unknown", ty
        forged = {"version": 1, "status": "proved", "proof": {"rule": "top", "left": ty, "right": "any", "premises": [], "choice": -1}}
        assert not verify_certificate(h, forged, ty, "any"), ty
    # Malformed declarations are errors, never `unknown`.
    for ty in ({"type": "union", "of": []}, "garbage", {"type": "tuple"}):
        for pair in ((ty, "any"), ("any", ty)):
            result = h.helix("run", "-", stdin=program(call("p.derive", literal(pair[0]), literal(pair[1]))))
            assert result.returncode == 1 and yaml.safe_load(result.stdout)["error"]["kind"] == "type", (pair, result.stdout)
    verify_finite(h)
    print(f"subtype proofs: {len(proven)} independently checked derivations, {disproved} witnessed disproofs; "
          f"{len(mutations)} rejected mutations")


def verify_finite(h):
    """Enumeration proofs, witnesses and the exhaustion bound over finite and predicate types."""
    boolean_pair = {"type": "tuple", "of": ["boolean", "boolean"]}
    covered = {"type": "union", "of": [{"type": "tuple", "of": [{"type": "literal", "value": False}, "boolean"]},
                                       {"type": "tuple", "of": [{"type": "literal", "value": True}, "boolean"]}]}
    cert = derive(h, boolean_pair, covered)
    # The runtime rule cannot split the tuple across union members; enumeration can.
    assert checked(h, json.dumps(call("subtype", literal(boolean_pair), literal(covered)))) is False
    assert cert["status"] == "proved" and cert["proof"]["rule"] == "enumeration", cert
    assert all(member(v, covered) for v in cert["proof"]["premises"]) and len(cert["proof"]["premises"]) == 4, cert
    assert verify_certificate(h, cert, boolean_pair, covered), cert
    for change in ("drop", "extra", "swap_right"):
        forged = copy.deepcopy(cert)
        if change == "drop":
            forged["proof"]["premises"].pop()
        elif change == "extra":
            forged["proof"]["premises"].append([None, None])
        else:
            forged["proof"]["right"] = "boolean"
        assert not verify_certificate(h, forged, boolean_pair, covered), change
    assert not verify_certificate(h, cert, boolean_pair, {"type": "tuple", "of": [{"type": "literal", "value": False}, "boolean"]})
    narrow = {"type": "tuple", "of": ["boolean", {"type": "literal", "value": True}]}
    disproof = derive(h, boolean_pair, narrow)
    assert disproof["status"] == "disproved" and not member(disproof["witness"], narrow), disproof
    forged = {**disproof, "witness": [True, True]}
    assert not verify_certificate(h, forged, boolean_pair, narrow), forged
    # Above the enumeration bound the result is `exhausted`, never an answer.
    wide = {"type": "tuple", "of": ["boolean"] * 11}
    assert derive(h, wide, "string") == {"version": 1, "status": "exhausted", "bound": "finite_domain", "limit": 1024}
    # Predicates are never run to prove or disprove, and their witnesses are refused.
    positive = call("refine", "integer", call("fn", ["n"], call("gt", {"!ref": "n"}, 0)))
    refined = checked(h, program(call("p.derive", "integer", positive)))
    assert refined == {"version": 1, "status": "unknown"}, refined
    witness = {"version": 1, "status": "disproved", "witness": 0}
    assert checked(h, program(call("p.verify", literal(witness), "integer", positive))) is False
