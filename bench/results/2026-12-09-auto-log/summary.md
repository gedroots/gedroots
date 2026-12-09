# Bench auto-log

Commit `983cb62`, 2026-12-09T21:30:57, system prompt `lean`, 30 runs.

| model | task | pass | points | cost | time | turns | tool calls | failed calls | input tokens | answer chars | views opened | logged | lead log | agent's own log | duplicates | views reopened |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| opus | T1 | 100% | 100% | $0.43 | 0.7 min | 18 | 16.7 | 0.0 | 456 k | 27 k | 4.0 | 100% | 100% | 100% | 0.0 | 0.0 |
| opus | T2 | 100% | 100% | $0.44 | 0.8 min | 20 | 19.0 | 0.0 | 597 k | 27 k | 5.0 | 100% | 100% | 100% | 0.0 | 0.0 |
| opus | T3 | 100% | 100% | $0.14 | 0.3 min | 9 | 8.0 | 0.0 | 206 k | 6 k | 2.0 | 33% | – | – | 0.0 | 0.0 |
| opus | T4 | 100% | 100% | $0.37 | 0.6 min | 18 | 16.7 | 0.0 | 424 k | 26 k | 5.0 | 100% | 100% | 100% | 0.0 | 0.0 |
| opus | T5 | 67% | 67% | $1.49 | 2.8 min | 94 | 94.3 | 0.0 | 3260 k | 77 k | 40.7 | 100% | 100% | 67% | 0.0 | 0.0 |
| sonnet | T1 | 100% | 100% | $0.19 | 0.6 min | 19 | 18.0 | 0.0 | 488 k | 23 k | 5.7 | 67% | 100% | 67% | 0.0 | 0.0 |
| sonnet | T2 | 100% | 100% | $0.23 | 0.7 min | 22 | 20.7 | 0.0 | 604 k | 25 k | 6.7 | 100% | 100% | 100% | 0.0 | 0.0 |
| sonnet | T3 | 100% | 100% | $0.07 | 0.3 min | 10 | 8.7 | 1.0 | 206 k | 8 k | 2.0 | 33% | – | – | 0.0 | 0.0 |
| sonnet | T4 | 100% | 100% | $0.18 | 0.5 min | 17 | 16.3 | 0.0 | 487 k | 23 k | 5.0 | 100% | 100% | 100% | 0.0 | 0.0 |
| sonnet | T5 | 67% | 67% | $0.79 | 2.0 min | 66 | 66.0 | 0.7 | 3245 k | 54 k | 28.0 | 67% | 100% | 67% | 0.0 | 0.0 |
| **opus** | **all** | **93%** | **93%** | **$0.57** | **1.1 min** | **32** | **30.9** | **0.0** | **989 k** | **33 k** | **11.3** | **87%** | **100%** | **92%** | **0.0** | **0.0** |
| **sonnet** | **all** | **93%** | **93%** | **$0.29** | **0.8 min** | **27** | **25.9** | **0.3** | **1006 k** | **26 k** | **9.5** | **73%** | **100%** | **83%** | **0.0** | **0.0** |

## Failures

- T3 sonnet #1: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 opus #1: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns
- T3 sonnet #2: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 sonnet #2: 2 failed calls: browse: no where_to_look entry of this lead has a <text> open the archive's site with <text>; locate_place: place search is turned off on this computer (offline)
- T3 sonnet #3: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 sonnet #3: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns
