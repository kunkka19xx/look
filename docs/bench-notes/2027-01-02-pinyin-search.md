# Pinyin search cost on 100k Han titles (2027-01-02)

Commands:

```bash
cargo run --release --manifest-path core/Cargo.toml --example pinyin_bench
cargo run --release --manifest-path tools/perf/Cargo.toml --bin query_engine_bench
```

Environment:

- OS: Windows x86_64
- profile: `release`
- synthetic Han stress set: `100,000` Han-named `File` candidates (`subtitle = None`), 3 warmup runs + 20 timed iterations averaged per query (`QueryEngine::search_scored(q, 20)`)
- before commit: `2042266` (unoptimized linear `POLYPHONE_OVERRIDES` scan + unmasked `pinyin_title_score` / mid-title loop)
- after: adds `is_polyphone_override_lead` first-char gate, 26-bit `prefix_first_mask` / `mid_first_mask`, and `has_v` fast path on `PinyinTitle`
- local `tools/perf` DB snapshot: `273` candidates (`pinyin_search_enabled = false`, default)

## 100k Han candidates (`pinyin_bench`, `--release`)

Same machine, same 100k dataset, comparing `pinyin_search_enabled = false` (default / `main` baseline), `pinyin_search_enabled = true` **before** (`2042266`), and `pinyin_search_enabled = true` **after** optimization:

| metric | `disabled` (default) | `enabled` before (`2042266`) | `enabled` after | before → after | overhead vs disabled |
| --- | ---: | ---: | ---: | ---: | ---: |
| `build_index` (100k Han) | `80.94 ms` | `206.76 ms` | `114.70 ms` | **-44.5%** (`-92.06 ms`) | `+33.76 ms` (`+0.34 us/title`) |
| `query = note` (0 hits) | `9.76 ms` | `16.37 ms` | `10.04 ms` | **-38.7%** (`-6.33 ms`) | `+0.28 ms` (`+2.9%`) |
| `query = zz` (0 hits) | `7.01 ms` | `11.26 ms` | `7.05 ms` | **-37.4%** (`-4.21 ms`) | `+0.04 ms` (`+0.6%`) |
| `query = wx` (20 hits) | `6.53 ms` | `13.66 ms` | `7.61 ms` | **-44.3%** (`-6.05 ms`) | `+1.08 ms` (`+16.5%`) |
| `query = weixin` (20 hits) | `9.13 ms` | `21.22 ms` | `11.48 ms` | **-45.9%** (`-9.74 ms`) | `+2.35 ms` (`+25.7%`) |
| `query = yinyue` (20 hits) | `8.99 ms` | `14.73 ms` | `11.51 ms` | **-21.9%** (`-3.22 ms`) | `+2.52 ms` (`+28.0%`) |
| `query = lvyou` (20 hits, `ü`) | `8.33 ms` | `15.28 ms` | `10.24 ms` | **-33.0%** (`-5.04 ms`) | `+1.91 ms` (`+22.9%`) |
| `query = 微信` (20 hits, Han) | `7.62 ms` | `7.93 ms` | `7.97 ms` | ~flat | `+0.35 ms` |

## `tools/perf` `query_engine_bench` (`--release`, `273` candidates, default config)

| query | p50 (us) | p95 (us) | avg (us) |
| --- | ---: | ---: | ---: |
| empty (`""`) | 16 | 20 | 17 |
| `sa` | 82 | 95 | 84 |
| `net` | 99 | 143 | 103 |
| `doc` | 91 | 110 | 95 |
| `visual` | 79 | 91 | 81 |
| `privacy security` | 142 | 190 | 148 |
| `a"safari` | 86 | 117 | 90 |
| `f"note` | 1 | 1 | 1 |
| `d"down` | 0 | 0 | 0 |
| `r"^visual.*` | 34 | 43 | 38 |

Fuzzy micro-bench (`avg/op`):

- `raw` / `launcher_like_short_queries`: `67 ns`
- `raw` / `gap_and_boundary_patterns`: `67 ns`
- `prepared_query` / `launcher_like_short_queries`: `36 ns`
- `prepared_query` / `gap_and_boundary_patterns`: `37 ns`

## Notes

- With `pinyin_search_enabled = false` (the default), non-Chinese and Japanese users pay zero index or query overhead.
- With `pinyin_search_enabled = true` on 100k Han titles:
  - First-char gating `POLYPHONE_OVERRIDES` cut index-time pinyin overhead by **~73%** (`+125.8 ms` → `+33.8 ms`).
  - 26-bit first-letter masks + `has_v` fast path brought unrelated ASCII queries (`note`, `zz`) down to **+0.6%–2.9%** over disabled baseline and sped up matching pinyin queries (`wx`, `weixin`) by **44%–46%**.
- Pure-ASCII titles short-circuit `PinyinTitle::from_text` before any allocation, so mixed/Latin-heavy indexes pay only for titles that actually contain Han characters.
