"""Summary of a bench run, and the comparison of two runs (before / after a change).

    python3 -I bench/report.py bench/results/2026-12-09-abc1234            # one run
    python3 -I bench/report.py bench/results/<before> bench/results/<after> # comparison
"""

import json
import pathlib
import statistics
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent))
import tasks  # noqa: E402


def _mean(xs):
    xs = [x for x in xs if x is not None]
    return statistics.mean(xs) if xs else None


def _lead_log(r, kinds=None):
    """The task's lead log grew during the run (only entries of `kinds` counted); `None` for a task
    without a lead to search."""
    lead = tasks.by_id([r["task"]])[0].lead
    if not lead:
        return None
    record, goal, seeded = lead
    for lg in r["grade"].get("logs", []):
        if lg["record"] == record and lg["lead"] == goal:
            if kinds is None:
                return 1.0 if lg["entries"] > seeded else 0.0
            # Before GEDRoots noted views itself, every entry was the agent's.
            found = lg.get("kinds", ["SEARCH"] * lg["entries"])[seeded:]
            return 1.0 if any(k in kinds for k in found) else 0.0
    return 0.0


def _fmt(x, kind):
    if x is None:
        return "–"
    return {"pct": f"{x:.0%}", "usd": f"${x:.2f}", "int": f"{x:.0f}", "s": f"{x / 60:.1f} min",
            "k": f"{x / 1000:.0f} k", "f1": f"{x:.1f}"}[kind]


# Metric name → (how to read it from a run, format).
METRICS = {
    "pass": (lambda r: 1.0 if r["grade"]["passed"] else 0.0, "pct"),
    "points": (lambda r: r["grade"]["points"] / max(1, r["grade"]["total"]), "pct"),
    "cost": (lambda r: r["agent"]["cost_usd"], "usd"),
    "time": (lambda r: r["agent"]["duration_s"], "s"),
    "turns": (lambda r: r["agent"]["turns"], "int"),
    "tool calls": (lambda r: r["agent"]["tool_calls"], "f1"),
    "failed calls": (lambda r: r["journal"]["failed"], "f1"),
    "input tokens": (lambda r: r["agent"]["input_tokens"], "k"),
    "answer chars": (lambda r: r["journal"]["answer_chars"], "k"),
    "views opened": (lambda r: r["views_opened"], "f1"),
    "logged": (lambda r: 1.0 if r["agent"]["tools"].get("note_research") else 0.0, "pct"),
    "lead log": (_lead_log, "pct"),
    "agent's own log": (lambda r: _lead_log(r, {"SEARCH", "CLUE", "HANDOFF"}), "pct"),
    "duplicates": (lambda r: len(r["grade"]["duplicates"]), "f1"),
    "views reopened": (lambda r: len(r["grade"]["views_reopened"]), "f1"),
}


def aggregate(runs):
    return {name: _mean([get(r) for r in runs]) for name, (get, _) in METRICS.items()}


def task_key(task):
    """T2 before T10."""
    return (len(task), task)


def tier(task):
    """T1–T5 are the first, easy tasks; T6 on are in the handwritten registers."""
    return "easy" if int(task[1:]) <= 5 else "hard"


def groups(runs):
    out = {}
    for r in runs:
        out.setdefault((r["model"], r["task"]), []).append(r)
    return dict(sorted(out.items(), key=lambda kv: (kv[0][0], task_key(kv[0][1]))))


def by_task(runs):
    """Pass rate of each model on each task, side by side: where the models differ."""
    models = sorted({r["model"] for r in runs})
    tasks = sorted({r["task"] for r in runs}, key=task_key)
    lines = ["| task | " + " | ".join(models) + " |", "|---|" + "---|" * len(models)]
    for t in tasks + ["easy", "hard"]:
        cells = []
        for m in models:
            rs = [r for r in runs if r["model"] == m and (r["task"] == t or tier(r["task"]) == t)]
            agg = aggregate(rs) if rs else None
            cells.append("–" if not agg else f"{_fmt(agg['pass'], 'pct')} ({_fmt(agg['cost'], 'usd')})")
        lines.append(f"| {t if t in tasks else '**' + t + '**'} | " + " | ".join(cells) + " |")
    return lines


def markdown(meta, runs):
    lines = [f"# Bench {meta['label']}", "",
             f"Commit `{meta['commit']}`, {meta['date']}, system prompt `{meta['system']}`, "
             f"method `{meta.get('method', 'none')}`, {len(runs)} runs.", ""]
    head = ["model", "task"] + list(METRICS)
    lines += ["| " + " | ".join(head) + " |", "|" + "---|" * len(head)]
    by_model = {}
    for (model, task), rs in groups(runs).items():
        by_model.setdefault(model, []).extend(rs)
        agg = aggregate(rs)
        lines.append("| " + " | ".join([model, task] + [_fmt(agg[m], METRICS[m][1]) for m in METRICS]) + " |")
    for model, rs in sorted(by_model.items()):
        agg = aggregate(rs)
        lines.append("| " + " | ".join([f"**{model}**", "**all**"] + [f"**{_fmt(agg[m], METRICS[m][1])}**"
                                                                      for m in METRICS]) + " |")
    lines += ["", "## Pass rate (cost) by task", ""] + by_task(runs)
    lines += ["", "## Failures", ""]
    for r in runs:
        g = r["grade"]
        missed = [c for res in g["results"] for c, ok in res["checks"].items() if not ok]
        notes = []
        if missed:
            notes.append("missed: " + ", ".join(missed))
        if g["duplicates"]:
            notes.append("duplicates: " + ", ".join(g["duplicates"]))
        if g["views_reopened"]:
            notes.append(f"reopened views {g['views_reopened'][0]}–{g['views_reopened'][-1]}")
        if r.get("timed_out"):
            notes.append("timed out")
        if r["agent"].get("stop") not in (None, "success"):
            notes.append(f"stopped: {r['agent']['stop']}")
        if r["journal"]["errors"]:
            notes.append(f"{len(r['journal']['errors'])} failed calls: " + "; ".join(r["journal"]["errors"][:3]))
        if notes:
            lines.append(f"- {r['task']} {r['model']} #{r['run']}: " + " · ".join(notes))
    return "\n".join(lines) + "\n"


def compare(before, after):
    """Per model, each metric before → after."""
    lines = [f"# Bench {before['meta']['label']} → {after['meta']['label']}", ""]
    models = sorted({r["model"] for r in before["runs"]} & {r["model"] for r in after["runs"]})
    tasks = sorted({r["task"] for r in before["runs"]} & {r["task"] for r in after["runs"]})
    lines += ["| model | metric | before | after |", "|---|---|---|---|"]
    for model in models:
        b = aggregate([r for r in before["runs"] if r["model"] == model and r["task"] in tasks])
        a = aggregate([r for r in after["runs"] if r["model"] == model and r["task"] in tasks])
        for m, (_, kind) in METRICS.items():
            lines.append(f"| {model} | {m} | {_fmt(b[m], kind)} | {_fmt(a[m], kind)} |")
    return "\n".join(lines) + "\n"


if __name__ == "__main__":
    dirs = [pathlib.Path(p) for p in sys.argv[1:]]
    data = [json.loads((d / "summary.json").read_text()) for d in dirs]
    if len(data) == 1:
        print(markdown(data[0]["meta"], data[0]["runs"]))
    else:
        print(compare(data[0], data[1]))
