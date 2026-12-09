"""Step, trace and saved-state observation contracts; run via manage.py test."""

import yaml
from tooling.test_checks import compare


def check(ctx):
    equalities = []

    def equal(name, actual, expected):
        equalities.append({"name": name, "actual": actual, "expected": expected})

    source = (ctx.root / "tests/cases/daily_inspection.yaml").read_text()
    initial = ctx.helix("step", "-", "--steps", "0", stdin=source)
    assert initial.returncode == 0 and not initial.stderr, initial
    ready = yaml.safe_load(initial.stdout)
    assert ready["status"] == "ready" and ready["transition"] == 0
    assert ready["restorable"] is False and ready["pending_effect"] is None
    stepped = ctx.helix("step", "-", stdin=source)
    active = yaml.safe_load(stepped.stdout)
    assert stepped.returncode == 0 and active["status"] == "running", stepped
    assert active["transition"] == 1 and active["location"] is not None
    trace = ctx.helix("trace", "-", stdin=source)
    assert trace.returncode == 0 and not trace.stderr, trace
    versions = list(yaml.safe_load_all(trace.stdout))
    equal("trace opens with step views", versions[:2], [ready, active])
    equal("trace transitions count up", [view["transition"] for view in versions], list(range(len(versions))))
    assert versions[-1]["status"] == "finished"
    normal = ctx.helix("run", "-", stdin=source)
    detailed = ctx.helix("run", "--details", "-", stdin=source)
    assert detailed.returncode == 0
    equal("final trace state is run --details", versions[-1]["state"], yaml.safe_load(detailed.stdout))
    assert len({str(view["location"]) for view in versions}) > 2
    limited = ctx.helix("trace", "-", "--limit", "2", stdin=source)
    assert limited.returncode == 0
    equal("trace --limit keeps a prefix", list(yaml.safe_load_all(limited.stdout)), versions[:3])
    final = ctx.helix("step", "-", "--steps", "10000", stdin=source)
    equal("step to completion is the last trace view", yaml.safe_load(final.stdout), versions[-1])
    for saved, status, kind in [(normal.stdout, "finished", "map"),
                                 (stepped.stdout, "running", "absent")]:
        result = ctx.helix("inspect", "-", stdin=saved)
        summary = yaml.safe_load(result.stdout)
        assert result.returncode == 0 and not result.stderr, result
        assert summary["status"] == status and summary["root"]["kind"] == kind
        assert summary["pending_effect"] is None
        if status == "running":
            assert summary["location"] == active["location"] and summary["continuations"] > 0
    # Effect requests stop traversal without execution and remain visible in saved views.
    effect_source = '{"!call": ["effect", "file_read", "must-not-be-read"]}'
    effect_trace = ctx.helix("trace", "-", stdin=effect_source)
    assert effect_trace.returncode == 0 and not effect_trace.stderr, effect_trace
    effect_versions = list(yaml.safe_load_all(effect_trace.stdout))
    effect = effect_versions[-1]
    assert effect["status"] == "signaled" and effect["restorable"] is False
    request = effect["pending_effect"]
    assert request["operation"] == "file_read" and request["payload"] == "must-not-be-read"
    equal("effect view matches its state", request, effect["state"]["pending_effect"])
    assert all(view["pending_effect"] is None for view in effect_versions[:-1])
    effect_step = ctx.helix("step", "-", "--steps", "10000", stdin=effect_source)
    assert effect_step.returncode == 0 and not effect_step.stderr, effect_step
    equal("effect step is the last trace view", yaml.safe_load(effect_step.stdout), effect)
    for label, saved in (("step view", effect_step.stdout), ("saved state", yaml.safe_dump(effect["state"]))):
        inspected_effect = ctx.helix("inspect", "-", stdin=saved)
        assert inspected_effect.returncode == 0 and not inspected_effect.stderr, inspected_effect
        summary = yaml.safe_load(inspected_effect.stdout)
        equal(f"inspect shows the pending effect of a {label}", [summary["status"], summary["pending_effect"]], ["signaled", request])
    # Saved reserved call maps and missing imports must remain inert data.
    inert = '{"status": "finished", "root": {"!call": ["import", "does-not-exist.yaml"]}}'
    result = ctx.helix("inspect", "-", stdin=inert)
    assert result.returncode == 0
    equal("saved call maps stay inert", yaml.safe_load(result.stdout)["root"], {"kind": "map", "size": 1})
    failed = ctx.helix("trace", "-", stdin='{"answer": {"!call": ["div", 1, 0]}}')
    assert failed.returncode == 1
    failure = list(yaml.safe_load_all(failed.stdout))[-1]
    equal("trace failure kind", failure["state"]["error"]["kind"], "divide_by_zero")
    inspected = ctx.helix("inspect", "-", stdin=yaml.safe_dump(failure["state"]))
    assert inspected.returncode == 0
    equal("inspect keeps the error", yaml.safe_load(inspected.stdout)["error"], failure["state"]["error"])
    pending = {"status": "signaled", "pending_effect": {"actor": "read_file", "arguments": ["example"]}}
    observed = ctx.helix("inspect", "-", stdin=yaml.safe_dump(pending))
    assert observed.returncode == 0
    equal("inspect keeps a hand-written pending effect", yaml.safe_load(observed.stdout)["pending_effect"], pending["pending_effect"])
    # A single-document inspector rejects streams, duplicate keys, arbitrary YAML and corrupt status.
    for bad in ("[", "42", "status: other", "status: ready\nstatus: error", "status: ready\n---\nstatus: finished"):
        assert ctx.helix("inspect", "-", stdin=bad).returncode == 2, bad
    for command in ("step", "trace", "inspect"):
        assert ctx.helix(command, "runtime/no-such-inspection-file.yaml").returncode == 2
    malformed = ctx.helix("step", "-", stdin="[")
    assert malformed.returncode == 1 and yaml.safe_load(malformed.stdout)["status"] == "error"
    check_profile(ctx, len(versions) - 1, source, effect_source, failure["state"]["error"])
    failures = compare(ctx, equalities)
    assert not failures, failures
    return []


def check_profile(ctx, advances, source, effect_source, expected_error):
    def profile(program, *args, code=0):
        result = ctx.helix("profile", "-", *args, stdin=program)
        assert result.returncode == code and not result.stderr, result
        report = yaml.safe_load(result.stdout)
        assert report["format"] == "helix.profile.v1", report
        return report

    report = profile(source)
    assert report["stop"] == "finished" and report["advances"] == advances, report
    assert report["attributed_transitions"] + report["other"]["transitions"] == advances, report
    assert {"add", "mul"} <= {row["actor"] for row in report["by_count"]}, report
    for ranking, metric in [("by_count", "transitions"), ("by_time", "elapsed_ns")]:
        costs = [row[metric] for row in report[ranking]]
        assert costs == sorted(costs, reverse=True), report
    repeated = "result: !call [map, !call [fn, [x], !call [add, !ref x, 1]], [1, 2, 3]]"
    count = profile(repeated)
    hot = next(row for row in count["by_count"] if row["actor"] == "add" and row["phase"] == "evaluate")
    assert hot["transitions"] == 3 and hot["location"]["path"][0] == "result" and hot["line"] == 1, hot
    short = profile(repeated, "--top", "1")
    assert len(short["by_count"]) == len(short["by_time"]) == 1 and short["site_count"] > 1, short
    limited = profile(repeated, "--limit", "2", code=1)
    assert limited["stop"] == "limit" and limited["advances"] == 2, limited
    imported = profile("m: !call [import, 'std:math']\nx: !call [m.square, 3]", "--top", "1000")
    assert any(row["location"]["source"] == "std:math" for row in imported["by_count"]), imported
    signaled = profile(effect_source)
    assert signaled["stop"] == "signaled" and signaled["pending_operation"] == "file_read", signaled
    failed = profile("answer: !call [div, 1, 0]", code=1)
    assert failed["error"]["kind"] == expected_error["kind"], failed
    malformed = profile("[", code=1)
    assert malformed["error"]["kind"] == "parse" and malformed["advances"] == 0, malformed
