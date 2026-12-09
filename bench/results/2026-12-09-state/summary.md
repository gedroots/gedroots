# Bench state

Commit `1286ba1`, 2026-12-09T21:35:39, system prompt `lean`, 30 runs.

| model | task | pass | points | cost | time | turns | tool calls | failed calls | input tokens | answer chars | views opened | logged | duplicates | views reopened |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| opus | T1 | 100% | 100% | $0.38 | 0.7 min | 18 | 17.0 | 0.0 | 461 k | 30 k | 3.7 | 100% | 0.0 | 0.0 |
| opus | T2 | 100% | 100% | $0.32 | 0.6 min | 16 | 14.7 | 0.0 | 366 k | 23 k | 3.0 | 100% | 0.0 | 0.0 |
| opus | T3 | 100% | 100% | $0.16 | 0.4 min | 10 | 9.0 | 0.0 | 225 k | 8 k | 2.0 | 100% | 0.0 | 0.0 |
| opus | T4 | 100% | 100% | $0.38 | 0.7 min | 18 | 17.0 | 0.0 | 422 k | 27 k | 5.0 | 100% | 0.0 | 0.0 |
| opus | T5 | 100% | 100% | $1.34 | 2.6 min | 95 | 94.0 | 0.0 | 2337 k | 75 k | 40.7 | 100% | 0.0 | 0.0 |
| sonnet | T1 | 67% | 67% | $0.26 | 0.9 min | 24 | 23.3 | 0.0 | 743 k | 28 k | 8.7 | 100% | 0.0 | 0.0 |
| sonnet | T2 | 100% | 100% | $0.22 | 0.8 min | 22 | 21.0 | 0.0 | 619 k | 20 k | 8.7 | 33% | 0.0 | 0.0 |
| sonnet | T3 | 100% | 100% | $0.07 | 0.3 min | 11 | 9.7 | 1.3 | 205 k | 8 k | 2.0 | 33% | 0.0 | 0.0 |
| sonnet | T4 | 100% | 100% | $0.19 | 0.6 min | 17 | 16.3 | 0.0 | 507 k | 23 k | 5.0 | 100% | 0.0 | 0.0 |
| sonnet | T5 | 33% | 33% | $0.82 | 2.2 min | 64 | 65.0 | 1.0 | 3641 k | 52 k | 27.7 | 33% | 0.0 | 0.0 |
| **opus** | **all** | **100%** | **100%** | **$0.51** | **1.0 min** | **31** | **30.3** | **0.0** | **762 k** | **33 k** | **10.9** | **100%** | **0.0** | **0.0** |
| **sonnet** | **all** | **80%** | **80%** | **$0.31** | **0.9 min** | **28** | **27.1** | **0.5** | **1143 k** | **26 k** | **10.4** | **60%** | **0.0** | **0.0** |

## Failures

- T3 sonnet #1: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 sonnet #1: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns
- T3 sonnet #2: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 sonnet #2: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns · 2 failed calls: browse: no where_to_look entry of this lead has a <text> open the archive's site with <text>; locate_place: place search is turned off on this computer (offline)
- T1 sonnet #3: missed: event, date, place, principal I2 linked, father I4 linked, mother I5 linked
- T3 sonnet #3: 2 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here; propose_change: failed to deserialize parameters: invalid type: string <text> expected usize
- T5 sonnet #3: 1 failed calls: browse: no where_to_look entry of this lead has a <text> open the archive's site with <text>
