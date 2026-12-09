# Bench main-7bec302

Commit `7bec302`, 2026-12-09T16:10:04, system prompt `lean`, 30 runs.

| model | task | pass | points | cost | time | turns | tool calls | failed calls | input tokens | answer chars | views opened | logged | duplicates | views reopened |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| opus | T1 | 100% | 100% | $0.49 | 0.6 min | 15 | 14.0 | 0.0 | 413 k | 49 k | 3.3 | 100% | 0.0 | 0.0 |
| opus | T2 | 100% | 100% | $0.48 | 0.7 min | 19 | 17.7 | 0.0 | 528 k | 42 k | 4.7 | 100% | 0.0 | 0.0 |
| opus | T3 | 100% | 100% | $0.22 | 0.4 min | 10 | 8.7 | 0.0 | 254 k | 20 k | 2.0 | 67% | 0.0 | 0.0 |
| opus | T4 | 100% | 100% | $0.58 | 0.7 min | 19 | 18.3 | 0.0 | 662 k | 54 k | 5.3 | 100% | 0.0 | 0.0 |
| opus | T5 | 67% | 67% | $2.80 | 2.4 min | 81 | 81.3 | 0.0 | 4930 k | 242 k | 35.0 | 100% | 0.0 | 0.0 |
| sonnet | T1 | 100% | 100% | $0.27 | 0.6 min | 17 | 16.3 | 0.3 | 633 k | 54 k | 4.7 | 100% | 0.0 | 0.0 |
| sonnet | T2 | 100% | 100% | $0.25 | 0.6 min | 17 | 16.0 | 0.0 | 585 k | 43 k | 6.0 | 67% | 0.0 | 0.0 |
| sonnet | T3 | 100% | 100% | $0.11 | 0.3 min | 11 | 10.3 | 1.3 | 230 k | 22 k | 2.0 | 0% | 0.0 | 0.0 |
| sonnet | T4 | 100% | 100% | $0.27 | 0.6 min | 18 | 16.7 | 0.0 | 706 k | 47 k | 5.0 | 100% | 0.0 | 0.0 |
| sonnet | T5 | 67% | 67% | $1.13 | 1.8 min | 61 | 60.7 | 0.7 | 3806 k | 175 k | 25.7 | 67% | 0.0 | 0.0 |
| **opus** | **all** | **93%** | **93%** | **$0.92** | **1.0 min** | **29** | **28.0** | **0.0** | **1357 k** | **81 k** | **10.1** | **93%** | **0.0** | **0.0** |
| **sonnet** | **all** | **93%** | **93%** | **$0.41** | **0.8 min** | **25** | **24.0** | **0.5** | **1192 k** | **68 k** | **8.7** | **67%** | **0.0** | **0.0** |

## Failures

- T3 sonnet #1: 2 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here; propose_change: failed to deserialize parameters: invalid type: string <text> expected usize
- T5 sonnet #1: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns
- T3 sonnet #2: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 sonnet #2: 1 failed calls: locate_place: place search is turned off on this computer (offline)
- T1 sonnet #3: 1 failed calls: browse: tab <id> was closed (by the user, or with the window): open the page again without <text>
- T3 sonnet #3: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 sonnet #3: 1 failed calls: locate_place: place search is turned off on this computer (offline)
- T5 opus #3: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns
