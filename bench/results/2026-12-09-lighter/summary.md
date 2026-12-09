# Bench lighter

Commit `9a40ae7`, 2026-12-09T17:10:44, system prompt `lean`, 30 runs.

| model | task | pass | points | cost | time | turns | tool calls | failed calls | input tokens | answer chars | views opened | logged | duplicates | views reopened |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| opus | T1 | 100% | 100% | $0.39 | 0.7 min | 16 | 15.0 | 0.0 | 389 k | 28 k | 4.0 | 100% | 0.0 | 0.0 |
| opus | T2 | 100% | 100% | $0.34 | 0.7 min | 17 | 15.7 | 0.0 | 420 k | 24 k | 3.0 | 100% | 0.0 | 0.0 |
| opus | T3 | 100% | 100% | $0.13 | 0.3 min | 9 | 8.0 | 0.0 | 188 k | 6 k | 2.0 | 0% | 0.0 | 0.0 |
| opus | T4 | 100% | 100% | $0.39 | 0.7 min | 18 | 17.3 | 0.0 | 450 k | 27 k | 5.0 | 100% | 0.0 | 0.0 |
| opus | T5 | 67% | 67% | $1.38 | 2.7 min | 92 | 92.0 | 0.0 | 2696 k | 74 k | 40.3 | 100% | 0.0 | 0.0 |
| sonnet | T1 | 67% | 67% | $0.22 | 0.7 min | 17 | 16.3 | 0.0 | 508 k | 25 k | 5.0 | 100% | 0.0 | 0.0 |
| sonnet | T2 | 100% | 100% | $0.18 | 0.6 min | 19 | 17.7 | 0.0 | 518 k | 17 k | 6.3 | 33% | 0.0 | 0.0 |
| sonnet | T3 | 100% | 100% | $0.08 | 0.3 min | 11 | 9.7 | 1.7 | 234 k | 8 k | 2.0 | 33% | 0.0 | 0.0 |
| sonnet | T4 | 100% | 100% | $0.19 | 0.6 min | 17 | 16.3 | 0.0 | 513 k | 23 k | 5.0 | 100% | 0.0 | 0.0 |
| sonnet | T5 | 100% | 100% | $0.73 | 1.9 min | 72 | 70.7 | 0.3 | 2170 k | 57 k | 29.7 | 100% | 0.0 | 0.0 |
| **opus** | **all** | **93%** | **93%** | **$0.53** | **1.0 min** | **30** | **29.6** | **0.0** | **829 k** | **32 k** | **10.9** | **80%** | **0.0** | **0.0** |
| **sonnet** | **all** | **93%** | **93%** | **$0.28** | **0.8 min** | **27** | **26.1** | **0.4** | **789 k** | **26 k** | **9.6** | **73%** | **0.0** | **0.0** |

## Failures

- T3 sonnet #1: 2 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here; propose_change: failed to deserialize parameters: invalid type: string <text> expected usize
- T3 sonnet #2: 2 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here; propose_change: failed to deserialize parameters: invalid type: string <text> expected usize
- T1 sonnet #3: missed: event, date, place, principal I2 linked, father I4 linked, mother I5 linked
- T3 sonnet #3: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 sonnet #3: 1 failed calls: locate_place: place search is turned off on this computer (offline)
- T5 opus #3: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns
