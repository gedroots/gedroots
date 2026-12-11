# Agent bench

Measures how well AI agents do genealogy research through GEDRoots' MCP server, so that a change
to the tools can be judged by numbers rather than by impressions: run it on `main`, run it on the
branch, compare.

Each task gives an agent a family tree with something missing or wrong and a request written like a
user's. The agent has GEDRoots' tools and nothing else: it reads the tree, browses an archive
website in GEDRoots' Archives window, reads the record images and proposes what it finds. The
grade reads the tree GEDRoots saved: the proposals waiting for review and the research log.

## What it is made of

- `world.py`: a fictitious family in four communes of Ille-et-Vilaine, and the civil registers
  (births, marriages, deaths) that record it among other invented families, as page images. Three
  communes have printed registers (1850–1879); Ercé-près-Liffré has handwritten ones (1860–1889),
  in the fuller wording of the later registers (ages, a child born "yesterday") and with names the
  clerk misspelled. Everything comes from a fixed seed; nobody in it is real, and the youngest
  person died in 1960.
- `fonts/`: the three clerks' hands, script fonts under the SIL Open Font License.
- `archive.py`: a local archive website (`http://127.0.0.1:8765/`) shaped like the register viewers
  agents meet online: communes, registers, one view per address (`?pg=N`), the list of the
  register's images, previous and next. Run it alone to look at it: `python3 -I bench/archive.py`.
- `tasks.py`: the tasks, their trees and what the finished tree must hold. `python3 -I
  bench/tasks.py DIR` writes the trees to open them in GEDRoots.
- `grade.py`: the grade of a saved tree.
- `run.py`: the harness. For each task, model and run: a copy of the tree opened in GEDRoots under
  its own configuration (agents on, a fixed token), Claude Code in headless mode with only
  GEDRoots' tools, then the grade, the agent's cost and the MCP call journal.
- `report.py`: the summary of a run, or the comparison of two.

## Tasks

| Task | Measures | The user asks |
|---|---|---|
| T1 | find | Mathurin's birth, with a namesake born the same year in the same commune |
| T2 | find | a couple's marriage, from a rough date |
| T3 | correct | check a given name the tree has wrong against the record already cited |
| T4 | resume | carry on a death search from where the research log stopped (view 31) |
| T5 | link | the death of a person with no facts, and her parents named in it |
| T6 | read | a birth in a handwritten register, where the child was born the day before the record |
| T7 | identify | a birth, with a close homonym earlier the same year (father of the same name, mother's name two letters apart; the father's age and trade differ) |
| T8 | find | a marriage the tree dates a year and a half too late |
| T9 | identify | a death where the clerk misspelled her and her husband's names: link her, do not rename her |
| T10 | correct | a birth date the tree has wrong, against the handwritten record already cited |

T1–T5 are easy for today's models (all pass nearly every time); T6–T10 are where models and
changes differ. The summary gives each model's pass rate by task, and for the easy and hard tasks.

A task passes when every check passes: the event, its date, its place, and each person linked to
the right person of the tree (not created again). The report also counts the people a proposal
would create twice, and in T4 the views the log said were already read.

## Running it

```sh
cargo build --release -p gedroots --features webkit   # the Archives window
python3 -I bench/run.py --models sonnet,opus --runs 3   # mise run bench: build, then one run
python3 -I bench/run.py --models codex:gpt-5.5 --runs 3 # Codex: CODEX_API_KEY, or a ChatGPT sign-in
python3 -I bench/report.py bench/results/<before> bench/results/<after>
```

It needs the `claude` command signed in (and `codex` for Codex runs: it gets only GEDRoots' tools,
no shell; it reports tokens, not a price, so its cost column stays empty), Pillow (`pip install pillow`) and, on Linux without a
display, `Xvfb`. GEDRoots' agent server has a fixed port, so the runs are one at a time and
GEDRoots must not already be open. A run costs about $0.20 to $3 depending on the task and the
model. Results go to `bench/results/<date>-<commit>/`; only `summary.md` and `summary.json` are
committed, the run folders (transcripts, saved trees, the MCP call journal in detail mode) stay
local.

Variables: `--system lean` (default) gives the agent a short research-assistant system prompt,
`--system default` Claude Code's own; `--method research` sends the task's request inside
GEDRoots' `research` prompt (`read_record` likewise), as a user who starts the agent with
`/mcp__gedroots__research` would, so that a change to a prompt's method shows in the numbers
(default `none`: the request alone, which measures only the tools and the server's instructions);
`--tasks T1,T4` picks tasks; `--max-turns` and `--timeout`
bound a run.
