"""Runs the bench: for each task, model and run, a fresh copy of the task's tree opened in GEDRoots,
an agent (Claude Code, headless) that only has GEDRoots' MCP tools, then the grade of the saved tree
and what the run cost.

    python3 -I bench/run.py --tasks T1,T2 --models sonnet,opus --runs 3

Needs a GEDRoots built with the Archives window (`cargo build --release -p gedroots --features
webkit`), the `claude` command signed in, and a display (an `Xvfb` is started when there is none).
Results go to `bench/results/<date>-<label>/`: one folder per run (transcript, MCP call journal,
saved tree, `result.json`) and `summary.json` + `summary.md` for all of them. GEDRoots' agent
server listens on a fixed port, so runs are one at a time.
"""

import argparse
import datetime
import json
import os
import pathlib
import shutil
import socket
import subprocess
import sys
import time

HERE = pathlib.Path(__file__).parent
sys.path.insert(0, str(HERE))
import archive  # noqa: E402
import grade  # noqa: E402
import report  # noqa: E402
import tasks  # noqa: E402

ROOT = HERE.parent
MCP_PORT = 47280
TOKEN = "bench"
PROMPTS = ROOT / "crates" / "gedroots" / "src" / "agent" / "prompts"


def request(task, method):
    """What the agent is asked: the user's words alone, or wrapped in one of GEDRoots' MCP prompts
    (`research`, `read_record`) the way the app serves it, so that a change to a prompt's method shows
    in the bench."""
    if method == "none":
        return task.prompt
    reading = (PROMPTS / "reading.md").read_text(encoding="utf-8").strip()
    template = (PROMPTS / f"{method}.md").read_text(encoding="utf-8")
    return template.replace("{reading}", reading).replace("{target}", f"My request: {task.prompt.strip()}")

# Lean system prompt: the agent is a research assistant, not a coding assistant.
LEAN = ("You are a genealogy research assistant working for the user of GEDRoots, a family tree app. Your only "
        "tools are GEDRoots' (mcp__gedroots): they read the family tree, browse archive websites in GEDRoots' "
        "Archives window, read record images, note searches in the research log and propose what you find; the "
        "user reviews every proposal. Do what the user asks, then end with a short summary in their language.")


def free(port):
    with socket.socket() as s:
        return s.connect_ex(("127.0.0.1", port)) != 0


def wait_port(port, timeout):
    end = time.time() + timeout
    while time.time() < end:
        if not free(port):
            return True
        time.sleep(0.3)
    return False


def display():
    """A display for GEDRoots: the current one, or a new Xvfb."""
    if os.environ.get("DISPLAY") or sys.platform != "linux":
        return None, os.environ.get("DISPLAY")
    xvfb = subprocess.Popen(["Xvfb", ":97", "-screen", "0", "1600x1000x24", "-nolisten", "tcp"],
                            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    time.sleep(1.5)
    return xvfb, ":97"


def start_app(app, tree, run_dir, disp):
    """GEDRoots on the tree, with agents on and its own config, data and journal."""
    config = run_dir / "config"
    env = dict(os.environ)
    if sys.platform == "darwin":
        # macOS ignores XDG: GEDRoots reads ~/Library/Application Support, so the run gets a home
        # of its own rather than the user's settings, agent token and recent files.
        env["HOME"] = str(run_dir / "home")
        config = run_dir / "home" / "Library" / "Application Support"
    (config / "GEDRoots").mkdir(parents=True, exist_ok=True)
    (config / "GEDRoots" / "agents").write_text(f"enabled=1\ntoken={TOKEN}\nclient=\n")
    env.update(XDG_CONFIG_HOME=str(config),
               XDG_DATA_HOME=str(run_dir / "data"),
               XDG_STATE_HOME=str(run_dir / "state"),
               XDG_CACHE_HOME=str(run_dir / "cache"),
               GEDROOTS_AGENT_LOG=str(run_dir / "agent-calls.jsonl"),
               GEDROOTS_AGENT_LOG_DETAIL="1",
               GEDROOTS_OFFLINE="1",
               GEDROOTS_LANG="fr")
    if disp:
        env["DISPLAY"] = disp
    log = open(run_dir / "app.log", "w")
    proc = subprocess.Popen([str(app), str(tree)], env=env, stdout=log, stderr=subprocess.STDOUT)
    if not wait_port(MCP_PORT, 30):
        proc.kill()
        raise RuntimeError(f"GEDRoots did not open its agent server (see {run_dir / 'app.log'})")
    time.sleep(2)  # the window and the tree
    return proc


def stop_app(proc):
    proc.terminate()
    try:
        proc.wait(10)
    except subprocess.TimeoutExpired:
        proc.kill()
        proc.wait()
    end = time.time() + 10
    while not free(MCP_PORT) and time.time() < end:
        time.sleep(0.2)


def claude_args(model, system, max_turns):
    mcp = {"mcpServers": {"gedroots": {"type": "http", "url": f"http://127.0.0.1:{MCP_PORT}/mcp",
                                       "headers": {"Authorization": f"Bearer {TOKEN}"}}}}
    args = ["claude", "-p", "--output-format", "stream-json", "--verbose", "--no-session-persistence",
            "--max-turns", str(max_turns), "--setting-sources", "", "--model", model,
            "--mcp-config", json.dumps(mcp), "--strict-mcp-config", "--tools", "",
            "--allowedTools=mcp__gedroots", "--disable-slash-commands"]
    if system == "lean":
        args += ["--system-prompt", LEAN]
    return args


def is_codex(model):
    """`codex` (its default model) or `codex:<model>` runs OpenAI's Codex CLI instead of Claude Code."""
    return model == "codex" or model.startswith("codex:")


def codex_home(run_dir, model, system):
    """A Codex configuration of its own for the run: GEDRoots' tools approved, no shell, no web, no
    image viewer, so that the agent has GEDRoots' tools only, like Claude Code in the bench."""
    home = run_dir / "codex"
    home.mkdir()
    name = model.partition(":")[2]
    lines = [f'model = "{name}"'] if name else []
    lines += ['approval_policy = "never"', 'sandbox_mode = "read-only"', 'web_search = "disabled"']
    if system == "lean":
        lines.append(f"developer_instructions = {json.dumps(LEAN)}")
    lines += ["", "[features]", "shell_tool = false", "view_image = false", "",
              "[mcp_servers.gedroots]", f'url = "http://127.0.0.1:{MCP_PORT}/mcp"',
              'bearer_token_env_var = "GEDROOTS_BENCH_TOKEN"', 'default_tools_approval_mode = "approve"',
              # Wait for GEDRoots' tools before the first turn, rather than start without them.
              "required = true", "startup_timeout_sec = 30", "tool_timeout_sec = 180"]
    (home / "config.toml").write_text("\n".join(lines) + "\n")
    # A ChatGPT sign-in is reused; otherwise CODEX_API_KEY must be set.
    own = pathlib.Path(os.environ.get("CODEX_HOME", pathlib.Path.home() / ".codex")) / "auth.json"
    if own.exists():
        shutil.copy(own, home / "auth.json")
    return home


def codex_args(run_dir):
    return ["codex", "exec", "--json", "--skip-git-repo-check", "--ephemeral", "--ignore-rules", "-C", str(run_dir / "cwd")]


def codex_metrics(path):
    """What Codex's JSONL events say, in the shape of `transcript_metrics`. Codex gives tokens, not a
    price: the cost stays empty."""
    m = dict(cost_usd=None, turns=0, duration_s=None, input_tokens=0, output_tokens=0, tool_calls=0,
             tool_errors=0, tools={}, answer="", stop=None)
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            e = json.loads(line)
        except json.JSONDecodeError:
            continue
        kind = e.get("type")
        item = e.get("item") or {}
        if kind == "item.completed" and item.get("type") == "mcp_tool_call":
            tool = item.get("tool") or "?"
            m["tools"][tool] = m["tools"].get(tool, 0) + 1
            m["tool_calls"] += 1
            if item.get("status") == "failed" or item.get("error"):
                m["tool_errors"] += 1
        elif kind == "item.completed" and item.get("type") == "agent_message":
            m["answer"] = item.get("text") or ""
            m["turns"] += 1
        elif kind == "turn.completed":
            u = e.get("usage") or {}
            m["input_tokens"] += u.get("input_tokens", 0)
            m["output_tokens"] += u.get("output_tokens", 0)
            m["stop"] = "success"
        elif kind == "turn.failed":  # "error" events are retries Codex recovers from
            m["stop"] = "error: " + json.dumps(e.get("error") or e.get("message"), ensure_ascii=False)[:300]
    return m


def transcript_metrics(path):
    """What the agent's transcript says: cost, turns, time, tokens, tool calls and failures."""
    m = dict(cost_usd=None, turns=None, duration_s=None, input_tokens=0, output_tokens=0, tool_calls=0,
             tool_errors=0, tools={}, answer="", stop=None)
    for line in path.read_text(encoding="utf-8", errors="replace").splitlines():
        try:
            e = json.loads(line)
        except json.JSONDecodeError:
            continue
        if e.get("type") == "assistant":
            for c in e.get("message", {}).get("content", []):
                if c.get("type") == "tool_use":
                    name = c.get("name", "").removeprefix("mcp__gedroots__")
                    m["tools"][name] = m["tools"].get(name, 0) + 1
                    m["tool_calls"] += 1
        elif e.get("type") == "user":
            for c in e.get("message", {}).get("content", []) if isinstance(e.get("message", {}).get("content"), list) else []:
                if c.get("type") == "tool_result" and c.get("is_error"):
                    m["tool_errors"] += 1
        elif e.get("type") == "result":
            u = e.get("usage", {})
            m.update(cost_usd=e.get("total_cost_usd"), turns=e.get("num_turns"),
                     duration_s=round((e.get("duration_ms") or 0) / 1000, 1), answer=e.get("result") or "",
                     stop=e.get("subtype"),
                     input_tokens=u.get("input_tokens", 0) + u.get("cache_read_input_tokens", 0)
                     + u.get("cache_creation_input_tokens", 0),
                     output_tokens=u.get("output_tokens", 0))
    return m


def journal_metrics(path):
    """What GEDRoots' MCP call journal says: calls, failures, time in GEDRoots, size of the answers."""
    m = dict(calls=0, failed=0, ms=0, answer_chars=0, images=0, largest=None, errors=[])
    if not path.exists():
        return m
    for line in path.read_text(encoding="utf-8").splitlines():
        try:
            e = json.loads(line)
        except json.JSONDecodeError:
            continue
        m["calls"] += 1
        m["ms"] += e.get("ms", 0)
        m["answer_chars"] += e.get("chars", 0)
        m["images"] += e.get("images", 0)
        if not e.get("ok", True):
            m["failed"] += 1
            m["errors"].append(f"{e.get('tool')}: {e.get('error')}")
        if m["largest"] is None or e.get("chars", 0) > m["largest"][1]:
            m["largest"] = (e.get("tool"), e.get("chars", 0))
    return m


def run_one(task, model, n, out, app, disp, system, max_turns, timeout, method="none"):
    run_dir = out / f"{task.id}-{model.replace(':', '_')}-{n}"
    if (run_dir / "result.json").exists():
        return json.loads((run_dir / "result.json").read_text())
    if run_dir.exists():
        shutil.rmtree(run_dir)
    run_dir.mkdir(parents=True)
    tree = run_dir / "tree.ged"
    tree.write_text(tasks.build(task.tree), encoding="utf-8")
    archive.HITS.clear()
    proc = start_app(app, tree, run_dir, disp)
    t0 = time.time()
    try:
        with open(run_dir / "transcript.jsonl", "w") as o, open(run_dir / "claude.err", "w") as e:
            empty = run_dir / "cwd"
            empty.mkdir()
            if is_codex(model):
                args = codex_args(run_dir) + [request(task, method)]
                env = dict(os.environ, CODEX_HOME=str(codex_home(run_dir, model, system)), GEDROOTS_BENCH_TOKEN=TOKEN)
            else:
                args, env = claude_args(model, system, max_turns) + [request(task, method)], None
            started = time.time()
            try:
                subprocess.run(args, cwd=empty, stdin=subprocess.DEVNULL, stdout=o, stderr=e, env=env, timeout=timeout,
                               check=False)
                timed_out = False
            except subprocess.TimeoutExpired:
                timed_out = True
            agent_s = round(time.time() - started, 1)
        time.sleep(4)  # GEDRoots saves once the tree has settled for a second
        if disp and shutil.which("import"):
            subprocess.run(["import", "-display", disp, "-window", "root", str(run_dir / "screen.png")],
                           check=False, stderr=subprocess.DEVNULL)
    finally:
        stop_app(proc)
    views = sorted({(code, v) for _, code, v in archive.HITS})
    g = grade.grade(task, tree.read_text(encoding="utf-8"), views)
    result = dict(task=task.id, family=task.family, model=model, run=n, system=system, timed_out=timed_out,
                  wall_s=round(time.time() - t0, 1), grade=g, views_opened=len(views), views=views,
                  agent=(codex_metrics if is_codex(model) else transcript_metrics)(run_dir / "transcript.jsonl"),
                  journal=journal_metrics(run_dir / "agent-calls.jsonl"))
    if result["agent"]["duration_s"] is None:  # Codex does not say how long it took
        result["agent"]["duration_s"] = agent_s
    (run_dir / "result.json").write_text(json.dumps(result, ensure_ascii=False, indent=2))
    a = result["agent"]
    print(f"{task.id} {model} #{n}: {'PASS' if g['passed'] else 'fail'} {g['points']}/{g['total']}, "
          f"${a['cost_usd'] or 0:.2f}, {a['turns']} turns, {a['tool_calls']} calls, {a['duration_s']} s", flush=True)
    return result


def regrade(out):
    """Grades the runs of a results folder again (after a change to the grade), from their saved trees."""
    summary = json.loads((out / "summary.json").read_text())
    for r in summary["runs"]:
        run_dir = out / f"{r['task']}-{r['model'].replace(':', '_')}-{r['run']}"
        task = tasks.by_id([r["task"]])[0]
        views = [tuple(v) for v in r.get("views", [])]
        g = grade.grade(task, (run_dir / "tree.ged").read_text(encoding="utf-8"), views)
        if not views:  # runs from before the views were kept: keep what was found then
            g["views_reopened"] = r["grade"]["views_reopened"]
        r["grade"] = g
        (run_dir / "result.json").write_text(json.dumps(r, ensure_ascii=False, indent=2))
    (out / "summary.json").write_text(json.dumps(summary, ensure_ascii=False, indent=2))
    (out / "summary.md").write_text(report.markdown(summary["meta"], summary["runs"]))
    print(out / "summary.md")


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--tasks", default="", help="comma-separated task ids (default: all)")
    ap.add_argument("--models", default="sonnet",
                    help="comma-separated models: Claude Code's (sonnet, opus…), or codex / codex:<model> for Codex")
    ap.add_argument("--runs", type=int, default=1)
    ap.add_argument("--app", default=str(ROOT / "target" / "release" / "gedroots"))
    ap.add_argument("--label", default="", help="name of the results folder (default: git commit)")
    ap.add_argument("--out", default=str(HERE / "results"))
    ap.add_argument("--system", choices=["default", "lean"], default="lean",
                    help="Claude Code's own system prompt, or a short research-assistant one")
    ap.add_argument("--method", choices=["none", "research", "read_record"], default="none",
                    help="send the user's request alone, or inside GEDRoots' MCP prompt of that name")
    ap.add_argument("--max-turns", type=int, default=60)
    ap.add_argument("--timeout", type=int, default=1200, help="seconds per run")
    ap.add_argument("--trees", metavar="DIR", help="only write the tasks' trees to DIR and stop")
    ap.add_argument("--regrade", metavar="DIR", help="grade the saved trees of a results folder again")
    a = ap.parse_args()

    if a.regrade:
        return regrade(pathlib.Path(a.regrade))

    chosen = tasks.by_id([t for t in a.tasks.split(",") if t])
    if a.trees:
        d = pathlib.Path(a.trees)
        d.mkdir(parents=True, exist_ok=True)
        for t in chosen:
            (d / f"{t.id}.ged").write_text(tasks.build(t.tree), encoding="utf-8")
        return
    if not free(MCP_PORT):
        sys.exit(f"port {MCP_PORT} is taken: quit GEDRoots first")
    commit = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=ROOT, capture_output=True,
                            text=True).stdout.strip() or "unknown"
    label = a.label or commit
    out = pathlib.Path(a.out) / f"{datetime.date.today().isoformat()}-{label}"
    out.mkdir(parents=True, exist_ok=True)
    server = archive.serve()
    xvfb, disp = display()
    results = []
    try:
        # Every task once before any twice: a run cut short still covers them all.
        for n in range(1, a.runs + 1):
            for model in a.models.split(","):
                for t in chosen:
                    results.append(run_one(t, model, n, out, pathlib.Path(a.app), disp, a.system, a.max_turns,
                                           a.timeout, a.method))
    finally:
        server.shutdown()
        if xvfb:
            xvfb.terminate()
    meta = dict(label=label, commit=commit, system=a.system, method=a.method,
                date=datetime.datetime.now().isoformat(timespec="seconds"))
    (out / "summary.json").write_text(json.dumps(dict(meta=meta, runs=results), ensure_ascii=False, indent=2))
    (out / "summary.md").write_text(report.markdown(meta, results))
    print(out / "summary.md")


if __name__ == "__main__":
    main()
