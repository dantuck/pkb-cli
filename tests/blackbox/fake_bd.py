"""The code of a stand-in `bd` that keeps issues in its fake's state."""

BD = r'''
if args[:1] == ["-C"]:
    args = args[2:]
issues = state.setdefault("issues", [])
flags = {args[i]: args[i + 1] for i in range(len(args) - 1) if args[i].startswith("--")}
command = args[0] if args else ""
if command == "where":
    print("/fake/.beads")
elif command == "list":
    print(json.dumps([i for i in issues if "--all" in args or i["status"] != "closed"]))
elif command == "create":
    issue = {"id": f"kb-{len(issues) + 1}", "title": flags.get("--title"), "status": "open",
             "priority": int(flags.get("--priority", 2)), "issue_type": flags.get("--type"),
             "due_at": flags.get("--due"), "created_at": "2026-01-01T00:00:00Z",
             "updated_at": "2026-01-01T00:00:00Z"}
    issues.append(issue)
    print(json.dumps(issue) if "--json" in args else "Created " + issue["id"])
elif command in ("defer", "undefer", "update", "close"):
    issue = next((i for i in issues if i["id"] == args[1]), None)
    if issue is None:
        sys.stderr.write("no such issue\n")
        sys.exit(1)
    if command == "defer":
        issue.update(status="deferred", defer_until="2099-01-01T00:00:00Z")
    elif command == "undefer":
        issue.update(status="open", defer_until=None)
    elif command == "close":
        issue["status"] = "closed"
    elif "--due" in flags:
        issue["due_at"] = flags["--due"] or None
    print("ok " + issue["id"])
'''
