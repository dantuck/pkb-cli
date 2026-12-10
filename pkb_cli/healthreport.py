"""`kb health`: whether kb is set up correctly (as `kb doctor`) and whether it has been working
(from the run records). Only reads, and never touches the network."""
import json
from datetime import datetime

from . import __version__
from . import health
from . import pkb_common as pc
from . import runlog
from . import service


def _jobs_and_errors(root, now):
    jobs, errors = [], {}
    for job in runlog.jobs(root):
        data = runlog.load(root, job)
        runs = runlog.recent(data["runs"], now)
        if not runs:
            continue
        failures = 0
        for run in reversed(runs):
            if run.get("ok"):
                break
            failures += 1
        for run in runs:
            for message in run.get("errors") or []:
                seen = errors.setdefault((job, message), {"job": job, "message": message, "count": 0,
                                                          "first": run["time"], "last": run["time"]})
                seen["count"] += 1
                seen["last"] = run["time"]
        # kb web only records what went wrong, so it has no runs to count
        jobs.append({"job": job, "last_run": runs[-1]["time"], "ok": bool(runs[-1].get("ok")),
                     "last_success": data.get("last_success"),
                     "failures_in_a_row": None if job == "web" else failures})
    return jobs, sorted(errors.values(), key=lambda e: datetime.fromisoformat(e["last"]), reverse=True)


def report(root):
    jobs, errors = _jobs_and_errors(root, datetime.now().astimezone())
    ok, todo = health.doctor_checks(root, check_auth=False)

    def clean(lines):
        return [runlog.redact(str(line)) for line in lines]

    return {"version": __version__, "services": service.service_info(), "jobs": jobs, "errors": errors,
            "doctor": {"ok": clean(ok), "todo": clean(t for t in todo if not getattr(t, "optional", False))}}


def cmd_health(args):
    out = report(pc.get_repo_root())
    if args.json:
        print(json.dumps(out))
        return 0
    for job in out["jobs"]:
        if job["failures_in_a_row"] is None and not job["ok"]:  # only records errors: no runs to judge
            print(f"{job['job']:<14} {'errors':<8} last error {job['last_run']}")
            continue
        state = "ok" if job["ok"] else "failing"
        print(f"{job['job']:<14} {state:<8} last run {job['last_run']}, last success {job['last_success'] or 'never'}")
    if not out["jobs"]:
        print("no background runs recorded in the last 7 days")
    for e in out["errors"]:
        print(f"\n{e['job']}: {e['message']}\n  {e['count']}x, {e['first']} to {e['last']}")
    for line in out["doctor"]["todo"]:
        print(f"\n[todo] {line}")
    return 0
