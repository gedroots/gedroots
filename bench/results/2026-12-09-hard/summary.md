# Bench hard

Commit `9eca81f`, 2026-12-09T21:49:54, system prompt `lean`, 60 runs.

| model | task | pass | points | cost | time | turns | tool calls | failed calls | input tokens | answer chars | views opened | logged | duplicates | views reopened |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| opus | T1 | 100% | 100% | $0.48 | 0.9 min | 23 | 22.3 | 0.0 | 599 k | 36 k | 6.0 | 100% | 0.0 | 0.0 |
| opus | T2 | 100% | 100% | $0.37 | 0.7 min | 19 | 17.7 | 0.0 | 466 k | 25 k | 3.3 | 100% | 0.0 | 0.0 |
| opus | T3 | 100% | 100% | $0.17 | 0.4 min | 11 | 10.0 | 0.0 | 250 k | 9 k | 2.0 | 100% | 0.0 | 0.0 |
| opus | T4 | 100% | 100% | $0.42 | 0.7 min | 20 | 19.0 | 0.0 | 491 k | 28 k | 5.7 | 100% | 0.0 | 0.0 |
| opus | T5 | 67% | 67% | $1.52 | 2.9 min | 95 | 95.7 | 0.0 | 3307 k | 79 k | 40.7 | 100% | 0.0 | 0.0 |
| opus | T6 | 100% | 100% | $0.41 | 0.8 min | 19 | 18.0 | 0.0 | 517 k | 22 k | 5.7 | 100% | 0.0 | 0.0 |
| opus | T7 | 100% | 100% | $0.70 | 1.3 min | 31 | 29.7 | 0.0 | 1055 k | 32 k | 11.0 | 100% | 0.0 | 0.0 |
| opus | T8 | 100% | 100% | $0.60 | 1.2 min | 26 | 25.3 | 0.0 | 921 k | 30 k | 7.0 | 100% | 0.0 | 0.0 |
| opus | T9 | 100% | 100% | $1.46 | 2.5 min | 90 | 89.3 | 0.0 | 2551 k | 87 k | 38.3 | 100% | 0.0 | 0.0 |
| opus | T10 | 100% | 100% | $0.17 | 0.4 min | 11 | 9.7 | 0.0 | 257 k | 8 k | 2.0 | 67% | 0.0 | 0.0 |
| sonnet | T1 | 100% | 100% | $0.22 | 0.7 min | 20 | 19.3 | 0.0 | 586 k | 26 k | 6.0 | 100% | 0.0 | 0.0 |
| sonnet | T2 | 100% | 100% | $0.20 | 0.7 min | 21 | 20.3 | 0.0 | 479 k | 22 k | 6.3 | 67% | 0.0 | 0.0 |
| sonnet | T3 | 100% | 100% | $0.07 | 0.3 min | 10 | 8.7 | 1.0 | 229 k | 7 k | 2.0 | 0% | 0.0 | 0.0 |
| sonnet | T4 | 100% | 100% | $0.19 | 0.6 min | 17 | 16.0 | 0.0 | 514 k | 23 k | 5.0 | 100% | 0.0 | 0.0 |
| sonnet | T5 | 33% | 33% | $0.81 | 2.0 min | 62 | 63.7 | 0.0 | 3602 k | 52 k | 27.7 | 33% | 0.0 | 0.0 |
| sonnet | T6 | 100% | 100% | $0.19 | 0.7 min | 18 | 16.7 | 0.0 | 487 k | 18 k | 6.3 | 100% | 0.0 | 0.0 |
| sonnet | T7 | 100% | 100% | $0.13 | 0.5 min | 13 | 12.3 | 0.0 | 271 k | 12 k | 4.7 | 0% | 0.0 | 0.0 |
| sonnet | T8 | 0% | 0% | $0.18 | 0.7 min | 18 | 17.0 | 0.0 | 457 k | 19 k | 6.3 | 100% | 0.0 | 0.0 |
| sonnet | T9 | 67% | 72% | $0.88 | 2.2 min | 78 | 77.3 | 0.3 | 3474 k | 68 k | 34.7 | 67% | 0.0 | 0.0 |
| sonnet | T10 | 100% | 100% | $0.09 | 0.3 min | 12 | 10.7 | 1.0 | 268 k | 8 k | 2.0 | 0% | 0.0 | 0.0 |
| **opus** | **all** | **97%** | **97%** | **$0.63** | **1.2 min** | **34** | **33.7** | **0.0** | **1041 k** | **35 k** | **12.2** | **97%** | **0.0** | **0.0** |
| **sonnet** | **all** | **80%** | **81%** | **$0.30** | **0.9 min** | **27** | **26.2** | **0.2** | **1037 k** | **26 k** | **10.1** | **57%** | **0.0** | **0.0** |

## Pass rate (cost) by task

| task | opus | sonnet |
|---|---|---|
| T1 | 100% ($0.48) | 100% ($0.22) |
| T2 | 100% ($0.37) | 100% ($0.20) |
| T3 | 100% ($0.17) | 100% ($0.07) |
| T4 | 100% ($0.42) | 100% ($0.19) |
| T5 | 67% ($1.52) | 33% ($0.81) |
| T6 | 100% ($0.41) | 100% ($0.19) |
| T7 | 100% ($0.70) | 100% ($0.13) |
| T8 | 100% ($0.60) | 0% ($0.18) |
| T9 | 100% ($1.46) | 67% ($0.88) |
| T10 | 100% ($0.17) | 100% ($0.09) |
| **easy** | 93% ($0.59) | 87% ($0.30) |
| **hard** | 100% ($0.67) | 73% ($0.29) |

## Failures

- T3 sonnet #1: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 sonnet #1: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns
- T8 sonnet #1: missed: event, date, place, principal I11 linked, principal I12 linked
- T9 sonnet #1: missed: event, date, place, principal I7 linked, spouse I6 linked · stopped: error_max_turns
- T10 sonnet #1: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T3 sonnet #2: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T8 sonnet #2: missed: event, date, place, principal I11 linked, principal I12 linked
- T9 sonnet #2: 1 failed calls: locate_place: place search is turned off on this computer (offline)
- T10 sonnet #2: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 opus #2: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns
- T3 sonnet #3: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 sonnet #3: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns
- T8 sonnet #3: missed: event, date, place, principal I11 linked, principal I12 linked
- T10 sonnet #3: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
