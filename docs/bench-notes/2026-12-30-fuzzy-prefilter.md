# Fuzzy scoring: reject impossible subsequences before DP

Compared with `67fe00c` on an Apple M5 Pro, macOS 27.2.1, rustc 1.97.1 (`-O`).
These are **nanoseconds per batch**, not end-to-end search times. Lower is better.

| Scenario | API | Scores per batch | Before | After |
| --- | --- | ---: | ---: | ---: |
| `launcher_like_short_queries` | raw | 90 | 3,875 | 2,042 |
| `launcher_like_short_queries` | prepared | 90 | 2,250 | 792 |
| `gap_and_boundary_patterns` | raw | 40 | 1,375 | 792 |
| `gap_and_boundary_patterns` | prepared | 40 | 1,041 | 416 |
| All non-prefix hits | prepared | 20 | 959 | 1,084 |

Used the fuzzy loops and inputs from `tools/perf/query_engine_bench.rs` in isolation, without index bootstrap or database queries. Each value is the median of 15 runs of the reported `p50_ns`, alternating which revision ran first. The short-query scenario uses 400 iterations per run; the other two use 600.

The last row isolates the extra scan when no candidate can be rejected. It uses `bench_fuzzy_prepared_queries` with queries `vsc`, `vs`, `sc`, `vcode` against `visual studio code`, `visual studio code insiders`, `vs code`, `microsoft visual studio code`, `~/apps/visual studio code.app`. Every pair still needs DP, costing about 6 ns extra per score here. Exact and prefix matches return before the filter.
