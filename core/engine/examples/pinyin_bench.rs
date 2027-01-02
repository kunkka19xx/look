//! Synthetic 100k Han-title benchmark for `pinyin_search_enabled`.
//!
//! Run with:
//! `cargo run --release --manifest-path core/Cargo.toml -p look-engine --example pinyin_bench`

use look_engine::QueryEngine;
use look_engine::config::RuntimeConfig;
use look_indexing::{Candidate, CandidateKind};
use std::hint::black_box;
use std::time::Instant;

fn synthetic_han_candidates(count: usize) -> Vec<Candidate> {
    const TITLES: &[&str] = &[
        "微信",
        "企业微信",
        "网易云音乐",
        "百度网盘",
        "腾讯云会议",
        "重庆银行账单.pdf",
        "2026年度财务报表.xlsx",
        "长截图说明文档.md",
        "旅游攻略整理.txt",
        "项目管理计划书.docx",
        "系统架构设计评审.pdf",
        "客户合同归档目录",
        "研发周报汇总.md",
        "学习笔记与参考资料",
        "重新开始测试数据.json",
        "星宿观测记录.csv",
    ];

    (0..count)
        .map(|i| {
            let base = TITLES[i % TITLES.len()];
            let title = format!("{base}_{i}");
            let path = format!("/docs/han/{i}/{title}");
            let mut candidate =
                Candidate::new(&format!("file:han-{i}"), CandidateKind::File, &title, &path);
            candidate.subtitle = None;
            candidate
        })
        .collect()
}

fn bench_mode(label: &str, candidates: &[Candidate], enabled: bool) {
    let config = RuntimeConfig {
        pinyin_search_enabled: enabled,
        ..Default::default()
    };

    let build_start = Instant::now();
    let engine = QueryEngine::new_with_config(candidates.to_vec(), &config);
    let build_ms = build_start.elapsed().as_secs_f64() * 1000.0;
    println!("[{label}] build_index_ms={build_ms:.2}");

    for query in ["note", "zz", "wx", "weixin", "yinyue", "lvyou", "微信"] {
        // Warm up
        for _ in 0..3 {
            black_box(engine.search_scored(query, 20));
        }
        let iters = 20;
        let q_start = Instant::now();
        let mut hits = 0usize;
        for _ in 0..iters {
            hits = black_box(engine.search_scored(query, 20)).len();
        }
        let avg_ms = q_start.elapsed().as_secs_f64() * 1000.0 / iters as f64;
        println!("  query={query:<8} avg_ms={avg_ms:.2} hits={hits}");
    }
}

fn main() {
    let count = 100_000;
    let candidates = synthetic_han_candidates(count);
    println!("# 100k Han candidates benchmark (count={count})");
    bench_mode("pinyin_disabled", &candidates, false);
    bench_mode("pinyin_enabled", &candidates, true);
}
