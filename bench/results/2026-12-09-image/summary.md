# Bench image

Commit `a459f7e`, 2026-12-09T21:20:14, system prompt `lean`, 30 runs.

| model | task | pass | points | cost | time | turns | tool calls | failed calls | input tokens | answer chars | views opened | logged | duplicates | views reopened |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| opus | T1 | 100% | 100% | $0.31 | 0.5 min | 13 | 11.7 | 0.0 | 301 k | 23 k | 3.3 | 100% | 0.0 | 0.0 |
| opus | T2 | 100% | 100% | $0.27 | 0.6 min | 13 | 12.3 | 0.0 | 316 k | 22 k | 3.0 | 100% | 0.0 | 0.0 |
| opus | T3 | 100% | 100% | $0.14 | 0.3 min | 8 | 7.3 | 0.0 | 187 k | 7 k | 2.0 | 33% | 0.0 | 0.0 |
| opus | T4 | 100% | 100% | $0.30 | 0.6 min | 14 | 13.0 | 0.0 | 361 k | 26 k | 5.0 | 100% | 0.0 | 0.0 |
| opus | T5 | 100% | 100% | $0.88 | 1.9 min | 50 | 49.3 | 0.7 | 947 k | 62 k | 35.7 | 100% | 0.0 | 0.0 |
| sonnet | T1 | 100% | 100% | $0.23 | 0.9 min | 23 | 22.3 | 0.0 | 474 k | 42 k | 13.3 | 100% | 0.0 | 0.0 |
| sonnet | T2 | 100% | 100% | $0.14 | 0.6 min | 14 | 13.0 | 0.3 | 331 k | 17 k | 5.7 | 100% | 0.0 | 0.0 |
| sonnet | T3 | 100% | 100% | $0.07 | 0.3 min | 9 | 7.7 | 1.0 | 187 k | 7 k | 2.0 | 33% | 0.0 | 0.0 |
| sonnet | T4 | 100% | 100% | $0.13 | 0.5 min | 14 | 12.7 | 0.0 | 319 k | 22 k | 5.0 | 100% | 0.0 | 0.0 |
| sonnet | T5 | 100% | 100% | $0.42 | 1.7 min | 43 | 41.7 | 0.3 | 1375 k | 53 k | 29.0 | 100% | 0.0 | 0.0 |
| **opus** | **all** | **100%** | **100%** | **$0.38** | **0.8 min** | **20** | **18.7** | **0.1** | **422 k** | **28 k** | **9.8** | **87%** | **0.0** | **0.0** |
| **sonnet** | **all** | **100%** | **100%** | **$0.20** | **0.8 min** | **20** | **19.5** | **0.3** | **537 k** | **28 k** | **11.0** | **87%** | **0.0** | **0.0** |

## Failures

- T3 sonnet #1: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 opus #1: 2 failed calls: browse: tab <id> was closed (by the user, or with the window): open the page again without <text>; browse: tab <id> was closed (by the user, or with the window): open the page again without <text>
- T2 sonnet #2: 1 failed calls: locate_place: place search is turned off on this computer (offline)
- T3 sonnet #2: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
- T5 sonnet #2: 1 failed calls: browse: no where_to_look entry of this lead has a <text> open the archive's site with <text>
- T3 sonnet #3: 1 failed calls: browse: nothing to search: the birth of this person is already sourced, or unknown here
