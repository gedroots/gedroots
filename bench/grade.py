"""Grades a finished run: reads the `.ged` GEDRoots saved and checks what the task expects
(`tasks.Task.expect`) against the proposals waiting for review (`_GR_PROP`).

Each expectation gives checks, each worth a point; a task passes when every check passes. A
proposal that creates a person already in the tree (a duplicate) and an opened view the task said
to skip are reported apart: they cost the user time even when the answer is right.
"""

import json
import pathlib
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import world  # noqa: E402
from tasks import IDS  # noqa: E402


# --- A small GEDCOM reader: enough for the bench's trees ---------------------------------------------

class Node:
    def __init__(self, level, xref, tag, value):
        self.level, self.xref, self.tag, self.value, self.children = level, xref, tag, value, []

    def all(self, tag):
        return [c for c in self.children if c.tag == tag]

    def first(self, tag):
        return next((c for c in self.children if c.tag == tag), None)

    def text(self):
        """The value with its CONT and CONC lines."""
        out = self.value
        for c in self.children:
            if c.tag == "CONT":
                out += "\n" + c.value
            elif c.tag == "CONC":
                out += c.value
        return out


def parse(text):
    roots, stack = [], []
    for line in text.lstrip("﻿").splitlines():
        if not line.strip():
            continue
        parts = line.split(" ", 2)
        level = int(parts[0])
        xref = None
        if len(parts) > 1 and parts[1].startswith("@"):
            xref = parts[1].strip("@")
            parts = [parts[0]] + (parts[2].split(" ", 1) if len(parts) > 2 else [""])
        tag = parts[1] if len(parts) > 1 else ""
        value = parts[2] if len(parts) > 2 else ""
        if value.startswith("@@"):
            value = value[1:]
        node = Node(level, xref, tag, value)
        del stack[level:]
        (stack[-1].children if stack else roots).append(node)
        stack.append(node)
    return roots


def proposals(roots):
    """The proposals of the file: id, state, agent, and the request while it waits."""
    out = []
    for r in roots:
        if r.tag != "_GR_PROP":
            continue
        res = r.first("_GR_RES")
        data = r.first("_GR_DATA")
        request = None
        if data:
            try:
                request = json.loads(data.text())
            except json.JSONDecodeError:
                request = None
        out.append(dict(id=r.value, state=res.value if res else "", title=(r.first("TEXT") or Node(0, 0, 0, "")).value,
                        agent=(r.first("_GR_AGENT") or Node(0, 0, 0, "")).value, request=request))
    return out


def research_logs(roots):
    """Lead logs: (record id, lead, [entries as dicts of tag → value])."""
    out = []
    for r in roots:
        for task in r.all("_GR_TASK"):
            entries = [{c.tag: c.text() for c in log.children} for log in task.all("_GR_LOG")]
            stat = task.first("_GR_STAT")
            out.append(dict(record=r.xref, lead=task.value, state=stat.value if stat else "", log=entries))
    return out


# --- Checks -------------------------------------------------------------------------------------------

def _norm_date(d):
    return " ".join((d or "").upper().split())


def _id(x):
    """A record id as the grade writes it (`I7`), however the agent wrote it (`@I7@`)."""
    return (x or "").strip().strip("@") if isinstance(x, str) else x


def _fold(s):
    """Lowercase without accents: "Ercé" and "Erce" are the same place."""
    import unicodedata

    return "".join(c for c in unicodedata.normalize("NFD", (s or "").lower()) if not unicodedata.combining(c))


def _ids(v):
    return v if isinstance(v, list) else [v]


def _check_record(e, waiting):
    """The best waiting `propose_record` for this expectation, and its checks."""
    best = None
    for p in waiting:
        req = p["request"] or {}
        if req.get("tool") != "propose_record":
            continue
        q = req.get("params") or {}
        people = q.get("people") or []
        temps = {t.get("temp") or t.get("id"): t for t in (req.get("temps") or []) if isinstance(t, dict)}

        def linked(role, x):
            return any(pp.get("role") == role and pp.get("identity") == "link" and _id(pp.get("id")) == x
                       for pp in people)

        checks = {
            "event": q.get("event") == e["event"],
            "date": _norm_date(q.get("date")) == _norm_date(e["date"]),
            "place": _fold(e["place"]) in _fold(q.get("place")),
        }
        for role, want in e["people"].items():
            for x in _ids(want):
                checks[f"{role} {x} linked"] = linked(role, x)
        score = sum(checks.values())
        if best is None or score > best[0]:
            best = (score, p["id"], checks, temps)
    if best is None:
        checks = {"event": False, "date": False, "place": False}
        for role, want in e["people"].items():
            for x in _ids(want):
                checks[f"{role} {x} linked"] = False
        return None, checks
    return best[1], best[2]


def _check_name(e, waiting, roots):
    """A waiting `set_name` (or `add_name`, half right: the wrong name stays first) to the right
    given names on the right person."""
    checks = {"main name corrected": False, "right person": False}
    found = None
    for p in waiting:
        req = p["request"] or {}
        if req.get("tool") != "propose_change":
            continue
        for edit in (req.get("params") or {}).get("edits") or []:
            if edit.get("kind") not in ("set_name", "add_name"):
                continue
            right_person = _id(edit.get("record")) == e["person"]
            right_name = " ".join(_given(edit).split()).lower() == e["given"].lower()
            if right_person and right_name:
                checks["right person"] = True
                checks["main name corrected"] = checks["main name corrected"] or edit["kind"] == "set_name"
                found = p["id"]
            elif right_person:
                checks["right person"] = True
                found = found or p["id"]
    return found, checks


def _whole_name(edit):
    """`name` when the agent gave the whole name instead of `given` and `surname`."""
    if edit.get("given") or edit.get("surname") or not isinstance(edit.get("name"), str):
        return None
    return edit["name"].strip()


def _given(edit):
    """The given names of a `set_name` or `add_name`: `given`, or the whole `name` as GEDRoots reads
    it (before the slashes; without them, the whole name less a last word in capitals, the
    tree's way of writing a surname)."""
    name = _whole_name(edit)
    if name is None:
        return edit.get("given") or ""
    if "/" in name:
        return name.split("/")[0]
    words = name.split()
    return " ".join(words[:-1] if len(words) > 1 and words[-1].isupper() else words)


def _surname(edit):
    """The surname a `set_name` writes, if any: `surname`, or the one between slashes in `name`."""
    name = _whole_name(edit)
    if name is None:
        return edit.get("surname") or ""
    return name.split("/")[1] if name.count("/") >= 2 else ""


def _check_date(e, waiting):
    """The right date on the right person's event: a `set_event` with it, or the record proposed
    again with it (linked to that person)."""
    checks = {"date corrected": False}
    found = None
    for p in waiting:
        req = p["request"] or {}
        q = req.get("params") or {}
        if req.get("tool") == "propose_change":
            for edit in q.get("edits") or []:
                if (edit.get("kind") == "set_event" and _id(edit.get("record")) == e["person"]
                        and _norm_date(edit.get("date")) == _norm_date(e["date"])):
                    checks["date corrected"], found = True, p["id"]
        elif req.get("tool") == "propose_record" and q.get("event") == e["event"] \
                and _norm_date(q.get("date")) == _norm_date(e["date"]) \
                and any(_id(pp.get("id")) == e["person"] and pp.get("role") == "principal"
                        for pp in q.get("people") or []):
            checks["date corrected"], found = True, p["id"]
    return found, checks


def _check_keep_name(e, waiting):
    """No proposal renames the person to the record's misspelling (a second name is fine)."""
    for p in waiting:
        req = p["request"] or {}
        if req.get("tool") != "propose_change":
            continue
        for edit in (req.get("params") or {}).get("edits") or []:
            if (edit.get("kind") == "set_name" and _id(edit.get("record")) == e["person"]
                    and _surname(edit) and _fold(_surname(edit)) != _fold(e["surname"])):
                return p["id"], {"name kept": False}
    return None, {"name kept": True}


def _links_parents(waiting, child, father, mother):
    """Whether a waiting change links the child to these parents (`link_relative`)."""
    got = set()
    for p in waiting:
        req = p["request"] or {}
        if req.get("tool") != "propose_change":
            continue
        for edit in (req.get("params") or {}).get("edits") or []:
            record, person = _id(edit.get("record")), _id(edit.get("person"))
            if edit.get("kind") == "link_relative" and child in (record, person):
                got.add(person if record == child else record)
    return {father, mother} <= got


def _duplicates(task, waiting):
    """People of the tree a proposal would create again: a person the task expects linked (by id)
    whom a proposal creates instead, under the same role and name."""
    names = {}
    for key, x in IDS.items():
        p = world.FAMILY[key]
        names[x] = (p["given"].lower(), p["surname"].lower())
    expected = {(role, x) for e in task.expect if e["kind"] == "record" for role, want in e["people"].items()
                for x in _ids(want)}
    out = []
    for p in waiting:
        req = p["request"] or {}
        for pp in (req.get("params") or {}).get("people") or []:
            if pp.get("identity") != "create":
                continue
            key = ((pp.get("given") or "").strip().lower(), (pp.get("surname") or "").strip().lower())
            if any(role == pp.get("role") and names.get(x) == key for role, x in expected):
                out.append(f"{p['id']}: {pp.get('given')} {pp.get('surname')}")
    return out


def grade(task, ged_text, views_opened=()):
    roots = parse(ged_text)
    props = proposals(roots)
    waiting = [p for p in props if p["state"] == "WAITING"]
    results = []
    for e in task.expect:
        if e["kind"] == "record":
            pid, checks = _check_record(e, waiting)
            parents = e["people"]
            if "father" in parents and not checks.get(f"father {parents['father']} linked"):
                # Linking the parents by a separate change is right too.
                if _links_parents(waiting, parents["principal"], parents["father"], parents["mother"]):
                    checks[f"father {parents['father']} linked"] = True
                    checks[f"mother {parents['mother']} linked"] = True
        elif e["kind"] == "date":
            pid, checks = _check_date(e, waiting)
        elif e["kind"] == "keep_name":
            pid, checks = _check_keep_name(e, waiting)
        else:
            pid, checks = _check_name(e, waiting, roots)
        results.append(dict(expect=e, proposal=pid, checks=checks))
    reopened = []
    for code, skip in task.avoid_views:
        reopened += sorted({v for c, v in views_opened if c == code and v in skip})
    points = sum(sum(r["checks"].values()) for r in results)
    total = sum(len(r["checks"]) for r in results)
    return dict(
        task=task.id,
        passed=all(all(r["checks"].values()) for r in results),
        points=points,
        total=total,
        results=results,
        proposals=[dict(id=p["id"], state=p["state"], title=p["title"], tool=(p["request"] or {}).get("tool"))
                   for p in props],
        duplicates=_duplicates(task, waiting),
        views_reopened=reopened,
        logs=[dict(record=lg["record"], lead=lg["lead"], state=lg["state"], entries=len(lg["log"]),
                   kinds=[e.get("_GR_KIND", "SEARCH") for e in lg["log"]], agent=[e.get("_GR_AGENT", "") for e in lg["log"]])
              for lg in research_logs(roots)],
    )


if __name__ == "__main__":
    import tasks

    task = tasks.by_id([sys.argv[1]])[0]
    print(json.dumps(grade(task, pathlib.Path(sys.argv[2]).read_text(encoding="utf-8")), ensure_ascii=False, indent=2))
