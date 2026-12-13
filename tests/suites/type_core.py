"""The type core (LANGUAGE.md#type-core) as an independent oracle, checked against production.

`member` and `equal` restate the core's value domain, equality and membership judgment without
consulting Helix. Fixed-seed generated types and values check that production membership agrees
with the core, that every proved `subtype` is sound for it, that `subtype` is complete on the
explicit finite fragment, and that emitted descriptors read back unchanged. A failure is minimized and
recorded in REGRESSIONS, which every run replays first; commit the record with its fix.
"""
import itertools
import json
import random

import yaml

from tests.suites.contracts import checked
from tests.suites.type_laws import batched

REGRESSIONS = "tests/fixtures/type_core/regressions.yaml"
SEED = 20261213
I64 = (-2 ** 63, 2 ** 63 - 1)
SCALARS = {"null": type(None), "boolean": bool, "integer": int, "float": float, "string": str,
           "list": list, "map": dict}


def number(value):
    return isinstance(value, (int, float)) and not isinstance(value, bool)


def equal(a, b):
    """Core value equality: numbers compare exactly across integer/float, booleans are not numbers."""
    if number(a) and number(b):
        return a == b
    if type(a) is not type(b):
        return False
    if isinstance(a, list):
        return len(a) == len(b) and all(equal(x, y) for x, y in zip(a, b))
    if isinstance(a, dict):
        return a.keys() == b.keys() and all(equal(a[k], b[k]) for k in a)
    return a == b


def member(value, spec, env=None):
    """The core membership judgment `value : spec`; `env` binds the nearest enclosing `rec`."""
    env = env or {}
    if isinstance(spec, str):
        return spec == "any" or (spec in SCALARS and type(value) is SCALARS[spec])
    kind = spec["type"]
    if kind == "literal":
        return equal(value, spec["value"])
    if kind == "enum":
        return any(equal(value, v) for v in spec["values"])
    if kind == "union":
        return any(member(value, part, env) for part in spec["of"])
    if kind == "intersection":
        return all(member(value, part, env) for part in spec["of"])
    if kind == "list":
        return isinstance(value, list) and all(member(item, spec["of"], env) for item in value)
    if kind == "map":
        return isinstance(value, dict) and all(
            member(k, spec.get("keys", "any"), env) and member(v, spec["of"], env) for k, v in value.items())
    if kind == "tuple":
        return isinstance(value, list) and len(value) == len(spec["of"]) and all(
            member(v, t, env) for v, t in zip(value, spec["of"]))
    if kind == "record":
        if not isinstance(value, dict) or value.keys() - spec["fields"].keys():
            return False
        for key, field in spec["fields"].items():
            optional = isinstance(field, dict) and field.get("type") in ("optional", "default")
            if key not in value:
                if not optional:
                    return False
            elif not member(value[key], field["of"] if optional else field, env):
                return False
        return True
    if kind == "rec":
        return member(value, spec["of"], {**env, spec["name"]: spec})
    if kind == "var":
        return member(value, env[spec["name"]], env)
    raise AssertionError(f"the type core does not cover {kind}")


def representations(value):
    """Every value equal to `value`: the denotation of `literal(value)`."""
    if number(value):
        found = [value]
        if isinstance(value, int) and float(value) == value:
            found.append(float(value))
        if isinstance(value, float) and value.is_integer() and I64[0] <= value <= I64[1]:
            found.append(int(value))
        if value == 0:
            found += [0.0, -0.0, 0]
        unique = []
        for item in found:
            if not any(type(item) is type(u) and repr(item) == repr(u) for u in unique):
                unique.append(item)
        return unique
    if isinstance(value, list):
        return [list(row) for row in itertools.product(*map(representations, value))]
    if isinstance(value, dict):
        keys = sorted(value)
        return [dict(zip(keys, row)) for row in itertools.product(*(representations(value[k]) for k in keys))]
    return [value]


def explicit(spec):
    """The listed values of an explicit finite type, or None outside that fragment."""
    if spec == "never":
        return []
    if isinstance(spec, dict) and spec["type"] == "literal":
        return [spec["value"]]
    if isinstance(spec, dict) and spec["type"] == "enum":
        return list(spec["values"])
    if isinstance(spec, dict) and spec["type"] == "union":
        parts = [explicit(part) for part in spec["of"]]
        return None if None in parts else [v for part in parts for v in part]
    return None


class Generator:
    """Fixed-seed core types, explicit finite types and values drawn from both."""
    LEAVES = ["any", "never", "null", "boolean", "integer", "float", "string", "list", "map"]
    DATA = [None, False, True, 0, -1, 1, 0.0, -0.0, 1.0, 1.5, 2 ** 53 + 1, float(2 ** 53), I64[1], I64[0],
            "", "x", [], [1], [1.0], ["x"], [[1]], {}, {"x": 1}, {"x": "x"}, {"y": None}]

    def __init__(self, seed):
        self.rng = random.Random(seed)

    def scalar(self):
        return self.rng.choice(self.DATA[:14] + ["", "x"])

    def datum(self, depth=2):
        roll = self.rng.random()
        if depth == 0 or roll < 0.5:
            return self.scalar()
        if roll < 0.75:
            return [self.datum(depth - 1) for _ in range(self.rng.randint(0, 2))]
        return {self.rng.choice("xyz"): self.datum(depth - 1) for _ in range(self.rng.randint(0, 2))}

    def finite(self):
        roll = self.rng.random()
        if roll < 0.35:
            return {"type": "literal", "value": self.datum(1)}
        if roll < 0.7:
            return {"type": "enum", "values": [self.datum(1) for _ in range(self.rng.randint(1, 3))]}
        return {"type": "union", "of": [self.finite() for _ in range(2)]}

    def type(self, depth=3, bound=()):
        rng = self.rng
        roll = rng.random()
        if bound and roll < 0.12:
            return {"type": "var", "name": rng.choice(bound)}
        if depth == 0 or roll < 0.3:
            return rng.choice(self.LEAVES)
        if roll < 0.4:
            return self.finite()
        inner = lambda: self.type(depth - 1, bound)
        kind = rng.choice(["union", "intersection", "list", "map", "tuple", "record", "rec"])
        if kind in ("union", "intersection"):
            # A `var` must stay guarded: unions and intersections do not guard it.
            return {"type": kind, "of": [self.type(depth - 1, ()) for _ in range(rng.randint(1, 3))]}
        if kind == "list":
            return {"type": "list", "of": inner()}
        if kind == "map":
            return {"type": "map", "of": inner()}
        if kind == "tuple":
            return {"type": "tuple", "of": [inner() for _ in range(rng.randint(0, 2))]}
        if kind == "record":
            fields = {}
            for name in rng.sample("xyz", rng.randint(0, 2)):
                field, wrap = inner(), rng.random()
                fields[name] = {"type": "optional", "of": field} if wrap < 0.3 else field
            return {"type": "record", "fields": fields}
        name = rng.choice("st")
        body = {"type": "union", "of": [self.type(0, ()), {"type": "list", "of": self.type(depth - 1, bound + (name,))}]}
        return {"type": "rec", "name": name, "of": body}

    def inhabitant(self, spec, depth=3, env=None):
        """A value built from `spec`'s structure, so most generated types meet members."""
        env, rng = env or {}, self.rng
        if isinstance(spec, str) or depth == 0:
            return self.datum(1)
        kind = spec["type"]
        pick = {"literal": lambda: spec["value"], "enum": lambda: rng.choice(spec["values"])}.get(kind)
        if pick:
            return rng.choice(representations(pick()))
        if kind in ("union", "intersection"):
            return self.inhabitant(rng.choice(spec["of"]), depth - 1, env)
        if kind == "list":
            return [self.inhabitant(spec["of"], depth - 1, env) for _ in range(rng.randint(0, 2))]
        if kind == "map":
            return {rng.choice("xy"): self.inhabitant(spec["of"], depth - 1, env)}
        if kind == "tuple":
            return [self.inhabitant(t, depth - 1, env) for t in spec["of"]]
        if kind == "record":
            return {k: self.inhabitant(f["of"] if isinstance(f, dict) and f.get("type") == "optional" else f, depth - 1, env)
                    for k, f in spec["fields"].items() if rng.random() < 0.8}
        if kind == "rec":
            return self.inhabitant(spec["of"], depth - 1, {**env, spec["name"]: spec})
        return self.inhabitant(env[spec["name"]], depth - 1, env)


def key(term):
    return json.dumps(term, sort_keys=True)


def subterms(term):
    """Smaller candidates for shrinking a type or value."""
    if isinstance(term, list):
        yield from term
        for i in range(len(term)):
            yield term[:i] + term[i + 1:]
    elif isinstance(term, dict):
        # A constructor's own operands are the largest steps toward a smaller type.
        if "type" in term and "of" in term:
            yield from term["of"] if isinstance(term["of"], list) else [term["of"]]
        for k, v in term.items():
            if isinstance(v, (list, dict)):
                for smaller in subterms(v):
                    yield {**term, k: smaller}
            if term.get("type") is None:
                rest = dict(term)
                rest.pop(k)
                yield rest
    for leaf in ("never", "any", "null", None, 0):
        if term != leaf:
            yield leaf


def minimize(case, fails):
    """Greedy shrink of every field of `case` while `fails(case)` still holds."""
    changed = True
    while changed:
        changed = False
        for field, term in list(case.items()):
            if field == "check":
                continue
            for smaller in subterms(term):
                candidate = {**case, field: smaller}
                try:
                    still = fails(candidate)
                except AssertionError:
                    still = False
                if still:
                    case, changed = candidate, True
                    break
    return case


class Checks:
    """Each check maps a list of cases to the failing ones, with production answers batched."""

    def __init__(self, h):
        self.h = h

    def ask(self, actor, pairs):
        unique = list({key(p): p for p in pairs}.values())
        return {key(p): a for p, a in zip(unique, batched(self.h, actor, unique))}

    def membership(self, cases):
        answers = self.ask("is", [[c["value"], c["type"]] for c in cases])
        return [c for c in cases if answers[key([c["value"], c["type"]])] != member(c["value"], c["type"])]

    def soundness(self, cases):
        answers = self.ask("subtype", [[c["left"], c["right"]] for c in cases])
        self.proved = sum(answers.values())
        return [c for c in cases if answers[key([c["left"], c["right"]])]
                and member(c["value"], c["left"]) and not member(c["value"], c["right"])]

    def completeness(self, cases):
        answers = self.ask("subtype", [[c["left"], c["right"]] for c in cases])
        expected = lambda c: all(member(r, c["right"]) for v in explicit(c["left"]) for r in representations(v))
        self.covered = sum(map(expected, cases))
        return [c for c in cases if answers[key([c["left"], c["right"]])] != expected(c)]

    def run(self, check, cases):
        return getattr(self, check)([{k: v for k, v in c.items() if k != "check"} for c in cases])


def record(h, failure):
    path = h.root / REGRESSIONS
    known = yaml.safe_load(path.read_text()) or []
    if key(failure) not in {key(k) for k in known}:
        path.write_text(yaml.safe_dump(known + [failure], sort_keys=True, allow_unicode=True))


def verify(h):
    checks = Checks(h)
    known = yaml.safe_load((h.root / REGRESSIONS).read_text()) or []
    for case in known:
        assert not checks.run(case["check"], [case]), f"recorded type-core regression fails again: {case}"

    gen = Generator(SEED)
    types = [gen.type() for _ in range(48)] + Generator.LEAVES
    values = Generator.DATA + [gen.inhabitant(t) for t in types for _ in range(4)]
    values = list({key(v): v for v in values}.values())
    finite = [gen.finite() for _ in range(40)]
    suites = {
        "membership": [{"type": t, "value": v} for t in types for v in values],
        "soundness": [{"left": l, "right": r, "value": v} for l, r in itertools.product(types, repeat=2) for v in values
                      if member(v, l)],
        "completeness": [{"left": l, "right": r} for l in finite for r in types + finite],
    }
    # Emitted descriptors read back unchanged, keeping scalar kinds and signed zero (`key` is exact JSON).
    emitted = checked(h, json.dumps({"types": {"!literal": types + finite}, "values": {"!literal": values}}))
    assert [key(t) for t in emitted["types"]] == [key(t) for t in types + finite], "type descriptors changed in emission"
    assert [key(v) for v in emitted["values"]] == [key(v) for v in values], "values changed in emission"
    for check, cases in suites.items():
        failures = checks.run(check, cases)
        if failures:
            smallest = minimize({"check": check, **failures[0]}, lambda c: bool(checks.run(c["check"], [c])))
            record(h, smallest)
            raise AssertionError(f"type core {check} counterexample ({len(failures)} found), minimized and recorded "
                                 f"in {REGRESSIONS}; fix it and commit the record: {smallest}")
    # Guard against a vacuous pass: the pools must exercise both answers of each relation.
    assert checks.proved > len(types) * 2 and 0 < checks.covered < len(suites["completeness"]), (checks.proved, checks.covered)
    counts = ", ".join(f"{len(cases)} {check}" for check, cases in suites.items())
    print(f"type core: seed {SEED}, {len(types)} types, {len(values)} values, {len(finite)} finite types; "
          f"{counts}; {checks.proved} proved pairs, {checks.covered} covered finite pairs; {len(known)} recorded regressions")
