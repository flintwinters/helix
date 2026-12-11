"""`helix find` contracts: ranked text search, structural type filters and honest unseen counts; run via manage.py test."""
import yaml
from tooling.test_checks import compare


def find(ctx, *args):
    result = ctx.helix("find", "--yaml", *args)
    assert result.returncode == 0, result
    return yaml.safe_load(result.stdout)


def names(report):
    return [(row["module"], row["name"]) for row in report["results"]]


def check(ctx):
    equalities = []

    def equal(name, actual, expected):
        equalities.append({"name": name, "actual": actual, "expected": expected})

    # Text: exact names outrank substrings, every word must match, scope narrows.
    report = find(ctx, "split")
    equal("exact name ranks first", list(names(report)[0]), ["std:text", "split"])
    assert ("std:text", "repeat") in names(find(ctx, "padding"))
    prefixes = find(ctx, "prefix", "--examples")
    assert ("std:list", "take") in names(prefixes)
    assert all(row["example"] for row in prefixes["results"] if row["name"] == "take")
    csv = find(ctx, "write", "csv", "--in", "std", "--returns", "string", "--examples")
    equal("csv dump ranks first", list(names(csv)[0]), ["std:csv", "dump"])
    assert "codec.dump" in csv["results"][0]["example"]
    compact = ctx.helix("find", "split", "zzzzqqq", "--in", "text", "--compact")
    assert compact.returncode == 0 and "No full matches." in compact.stdout, compact
    assert "text.split(" in compact.stdout and "text: !call [import, 'std:text']" in compact.stdout, compact
    equal("compact keeps results", find(ctx, "split", "--compact")["results"], report["results"])
    args = ("find", "take", "--in", "list", "--limit", "1", "--examples")
    compact = ctx.helix(*args, "--compact")
    signatures = ctx.helix(*args, "--signatures-only")
    assert compact.returncode == signatures.returncode == 0
    first, rest = compact.stdout.split("\n", 1)
    assert "  # " in first
    equal("signatures-only drops examples", signatures.stdout, first.split("  # ", 1)[0] + "\n" + rest)
    assert all(row["kind"] in ("builtin", "std") and row["next"].startswith("helix ") for row in report["results"])
    equal("builtin exact name", find(ctx, "add", "--in", "builtins")["results"][0]["name"], "add")
    partial = find(ctx, "split", "zzzzqqq")
    equal("partial match has no results", [partial["total"], partial["results"]], [0, []])
    assert any(item["name"] == "split" for item in partial["suggestions"])

    # Structure: parameter types match distinct parameters, result types match as written.
    strings = find(ctx, "--takes", "string", "--takes", "string", "--returns", "list_of(string)")
    split = next(row for row in strings["results"] if row["name"] == "split")
    equal("split signature", [split["params"], split["returns"]],
          [[{"name": "source", "type": "string"}, {"name": "separator", "type": "string"}], "list_of(string)"])
    # `replace` documents that it follows split's rules, so only `split` itself must be filtered out.
    three = find(ctx, "--takes", "string", "--takes", "string", "--takes", "string", "--in", "text", "split")
    equal("three string parameters exclude split", ("std:text", "split") in names(three), False)
    wildcard = find(ctx, "--returns", "list_of(_)", "--in", "text")
    assert ("std:text", "split") in names(wildcard)
    assert find(ctx, "--arity", "2", "--in", "text")["results"]
    assert all(row["arity"]["min"] <= 2 for row in find(ctx, "--arity", "2", "--in", "builtins")["results"])

    # Builtins carry written types too; `number` abbreviates union(integer, float) and unions match by alternative.
    each = find(ctx, "--takes", "list", "--takes", "function", "--in", "builtins")
    assert {"map", "filter", "fold"} <= {row["name"] for row in each["results"]}, names(each)
    arithmetic = find(ctx, "--takes", "integer", "--returns", "float", "--in", "builtins")
    assert {"add", "div"} <= {row["name"] for row in arithmetic["results"]} and "len" not in {row["name"] for row in arithmetic["results"]}
    assert find(ctx, "--takes", "any", "--in", "builtins")["results"], "`any` is matched as written"
    assert all(row["params"] is not None and row["returns"] for row in find(ctx, "--in", "builtins", "--limit", "500")["results"])

    # Types cannot see unannotated entries, and the report says how many.
    assert strings["unseen_by_types"] > 0
    shown = ctx.helix("find", "--takes", "string")
    assert shown.returncode == 0 and "lack type annotations" in shown.stdout and "next:" in shown.stdout

    # Failures name the rejected input and the correction.
    for bad, hint in ((["--takes", "list_of("], "list_of(string)"), (["--in", "nope"], "builtins"), (["--bogus"], "usage"), (["--arity", "x"], "integer"), (["--takes"], "requires a value")):
        result = ctx.helix("find", *bad)
        assert result.returncode == 2 and hint in result.stderr, (bad, result)
    failures = compare(ctx, equalities)
    assert not failures, failures
    return []
