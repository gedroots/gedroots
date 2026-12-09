# Bench recurring-errors

Commit `d673703`, 2026-12-09T21:42:28, system prompt `lean`, 30 runs.

| model | task | pass | points | cost | time | turns | tool calls | failed calls | input tokens | answer chars | views opened | logged | duplicates | views reopened |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| opus | T1 | 100% | 100% | $0.38 | 0.6 min | 15 | 14.0 | 0.0 | 370 k | 26 k | 3.3 | 100% | 0.0 | 0.0 |
| opus | T2 | 100% | 100% | $0.32 | 0.6 min | 16 | 14.7 | 0.0 | 384 k | 22 k | 3.0 | 100% | 0.0 | 0.0 |
| opus | T3 | 100% | 100% | $0.15 | 0.3 min | 9 | 7.7 | 0.0 | 209 k | 8 k | 2.0 | 100% | 0.0 | 0.0 |
| opus | T4 | 100% | 100% | $0.38 | 0.7 min | 18 | 17.3 | 0.0 | 429 k | 27 k | 5.0 | 100% | 0.0 | 0.0 |
| opus | T5 | 100% | 100% | $1.75 | 2.7 min | 98 | 96.7 | 0.0 | 2751 k | 77 k | 41.0 | 100% | 0.0 | 0.0 |
| sonnet | T1 | 100% | 100% | $0.29 | 0.9 min | 30 | 28.7 | 0.0 | 715 k | 31 k | 10.3 | 100% | 0.0 | 0.0 |
| sonnet | T2 | 100% | 100% | $0.22 | 0.7 min | 22 | 21.0 | 0.3 | 576 k | 20 k | 8.0 | 100% | 0.0 | 0.0 |
| sonnet | T3 | 100% | 100% | $0.06 | 0.2 min | 7 | 6.0 | 0.0 | 160 k | 6 k | 2.0 | 0% | 0.0 | 0.0 |
| sonnet | T4 | 100% | 100% | $0.19 | 0.6 min | 17 | 16.0 | 0.0 | 541 k | 22 k | 5.0 | 100% | 0.0 | 0.0 |
| sonnet | T5 | 67% | 67% | $0.74 | 1.9 min | 70 | 69.3 | 0.3 | 2573 k | 56 k | 29.3 | 67% | 0.0 | 0.0 |
| **opus** | **all** | **100%** | **100%** | **$0.60** | **1.0 min** | **31** | **30.1** | **0.0** | **829 k** | **32 k** | **10.9** | **100%** | **0.0** | **0.0** |
| **sonnet** | **all** | **93%** | **93%** | **$0.30** | **0.9 min** | **29** | **28.2** | **0.1** | **913 k** | **27 k** | **10.9** | **73%** | **0.0** | **0.0** |

## Failures

- T5 sonnet #1: 1 failed calls: locate_place: place search is turned off on this computer (offline)
- T2 sonnet #2: 1 failed calls: locate_place: place search is turned off on this computer (offline)
- T5 sonnet #3: missed: event, date, place, principal I8 linked, father I4 linked, mother I5 linked · stopped: error_max_turns
