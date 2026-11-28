"""How `kb setup`, `kb doctor` and the project `check` commands print their findings: symbols
and color on a terminal, plain [ok]/[todo] text anywhere else (pipes, scripts, kb web), each
fix command on a line of its own."""
import os
import sys

# kind -> (symbol, plain marker, ANSI color)
MARKS = {"ok": ("✓", "[ok]  ", "32"), "todo": ("!", "[todo]", "33"), "optional": ("-", "[opt] ", "2")}


class Note(str):
    """A finding with its fix command and importance kept apart, for printing. As a str it is
    still the one-line message, which is what kb web shows."""

    def __new__(cls, summary, fix=None, optional=False, text=None):
        if text is None:
            text = f"{summary} -- run `{fix}`" if fix else summary
        self = super().__new__(cls, text)
        self.summary, self.fix, self.optional = summary, fix, optional
        return self


def from_finding(finding):
    """A project check's {issue, path?, fix?} dict as a Note."""
    issue, fix = finding["issue"], finding.get("fix")
    prefix = f"{finding['path']}: " if "path" in finding else ""
    text = prefix + issue + (f" (fix: {fix})" if fix else "")
    # an issue that is itself a Note carries its own command
    return Note(prefix + getattr(issue, "summary", issue), fix=fix or getattr(issue, "fix", None), text=text)


def needs_attention(todo):
    """The findings that are problems, leaving out the optional extras."""
    return [t for t in todo if not getattr(t, "optional", False)]


def _can_encode(stream, text):
    try:
        text.encode(getattr(stream, "encoding", None) or "ascii")
    except (UnicodeError, LookupError):
        return False
    return True


def print_report(title, ok, todo):
    out = sys.stdout
    styled = out.isatty() and os.environ.get("TERM") != "dumb"
    symbols = styled and _can_encode(out, "".join(m[0] for m in MARKS.values()))
    color = styled and not os.environ.get("NO_COLOR")  # https://no-color.org

    def paint(code, text):
        return f"\033[{code}m{text}\033[0m" if color else text

    def show(kind, item):
        symbol, plain, code = MARKS[kind]
        mark = symbol if symbols else plain
        indent = " " * (len(mark) + 3)
        summary = getattr(item, "summary", item).replace("\n", "\n" + indent)
        print(f"  {paint(code, mark)} {summary}")
        if getattr(item, "fix", None):
            print(f"{indent}  {paint('36', item.fix)}")

    problems = needs_attention(todo)
    optional = [t for t in todo if getattr(t, "optional", False)]

    print(paint("1", title) + "\n")
    for item in ok:
        show("ok", item)
    for item in problems:
        show("todo", item)
    if optional:
        print("\n" + paint("1", "Optional"))
        for item in optional:
            show("optional", item)
    if ok or todo:
        print()
    if not problems:
        print(paint("32", "All clear."))
    else:
        n = len(problems)
        print(paint("33", f"{n} item{' needs' if n == 1 else 's need'} attention."))
