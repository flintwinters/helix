"""List, and only on explicit request delete, stale top-level entries of runtime/.

runtime/ collects generated artifacts and scratch work that nothing else removes. An entry is a
candidate when its own modification time is older than the cutoff and the tooling does not
keep it as durable state (usage log, build locks, frozen executables, benchmark evidence).
"""
import os
import shutil
import time
from pathlib import Path

from tooling.output import emit

# Durable state that tooling reads back or locks; pruning it would lose evidence or race users.
KEPT = ("usage.sqlite3", "usage.sqlite3-wal", "usage.sqlite3-shm", "build.lock", "build.stamp",
        "execution-binary", "agent-bench")


def size(path):
    """Bytes under `path` without following symlinks; unreadable parts count as zero."""
    if path.is_symlink() or not path.is_dir():
        return path.lstat().st_size
    total = 0
    for directory, _, files in os.walk(path, onerror=lambda _: None):
        for name in files:
            try:
                total += os.lstat(os.path.join(directory, name)).st_size
            except OSError:
                pass
    return total


def remove(path):
    if path.is_dir() and not path.is_symlink():
        shutil.rmtree(path)
    else:
        path.unlink()


def prune(root, *, older_than_days, delete, sizes, output_format):
    runtime = Path(root) / "runtime"
    cutoff = time.time() - older_than_days * 86400
    candidates, errors = [], []
    for path in sorted(runtime.iterdir()) if runtime.is_dir() else []:
        status = path.lstat()
        if path.name in KEPT or status.st_mtime >= cutoff:
            continue
        entry = {"path": path.relative_to(root).as_posix(),
                 "modified": time.strftime("%Y-%m-%dT%H:%M:%S", time.localtime(status.st_mtime)),
                 "owner_uid": status.st_uid}
        if sizes:
            entry["bytes"] = size(path)
        if delete:
            try:
                remove(path)
                entry["deleted"] = True
            except OSError as error:
                entry["deleted"] = False
                errors.append(f"{entry['path']}: {error.strerror or error}")
        candidates.append(entry)
    code = 1 if errors else 0
    report = {"command": "prune", "status": "failed" if errors else "ok", "exit_code": code,
              "older_than_days": older_than_days, "deleted": delete, "kept": list(KEPT),
              "candidates": candidates, "errors": errors}
    if not delete:
        report["next"] = "rerun with --delete to remove these candidates"
    if sizes:
        report["candidate_bytes"] = sum(entry["bytes"] for entry in candidates)
    if output_format == "yaml":
        emit(report)
        return code
    for entry in candidates:
        state = "" if not delete else " deleted" if entry["deleted"] else " NOT deleted"
        print(f"{entry['modified']} uid={entry['owner_uid']}"
              + (f" {entry['bytes']}B" if sizes else "") + f" {entry['path']}{state}")
    print(f"{len(candidates)} candidates older than {older_than_days} days"
          + (f", {report['candidate_bytes']} bytes" if sizes else "")
          + ("" if delete else "; rerun with --delete to remove them"))
    for error in errors:
        print(f"error: {error}")
    return code
