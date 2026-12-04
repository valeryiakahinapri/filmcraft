//! The quota-eviction plan (pure rules from `src/storage_rules.rs`): what the browser's
//! `QuotaExceededError` removes, in which order, and when it stops. The OPFS glue that carries
//! the plan out is wasm-only; these rules run natively.

#[path = "../../src/storage_rules.rs"]
mod rules;

use rules::evict_plan;

fn files(entries: &[(f64, u64, &str)]) -> Vec<(f64, u64, String)> {
    entries.iter().map(|(m, s, p)| (*m, *s, (*p).to_string())).collect()
}

fn paths(plan: &[(String, u64)]) -> Vec<&str> {
    plan.iter().map(|(p, _)| p.as_str()).collect()
}

#[test]
fn the_oldest_files_go_first() {
    let plan = evict_plan(files(&[(3.0, 10, "media/new.mp4"), (1.0, 10, "media/old.mp4"), (2.0, 10, "proxies/mid.mp4")]), 25);
    assert_eq!(paths(&plan), ["media/old.mp4", "proxies/mid.mp4", "media/new.mp4"]);
}

#[test]
fn the_plan_stops_once_the_need_plus_headroom_is_covered() {
    // 2 MiB needed + 4 MiB headroom = a 6 MiB target: two 3 MiB files cover it exactly, and a
    // third is left alone.
    let mib = 1u64 << 20;
    let plan = evict_plan(files(&[(0.0, 3 * mib, "a"), (1.0, 3 * mib, "b"), (2.0, 3 * mib, "c")]), 2 * mib);
    assert_eq!(paths(&plan), ["a", "b"]);
    assert_eq!(plan.iter().map(|(_, s)| s).sum::<u64>(), 6 * mib);
}

#[test]
fn the_headroom_covers_a_small_write_with_one_small_file() {
    // A 1-byte write still asks for 4 MiB past it, so a 3 MiB file alone does not satisfy the
    // plan — the next file is taken too.
    let plan = evict_plan(files(&[(0.0, 3 << 20, "a"), (1.0, 1 << 20, "b")]), 1);
    assert_eq!(paths(&plan), ["a", "b"]);
}

#[test]
fn equal_timestamps_break_ties_by_path() {
    let plan = evict_plan(files(&[(1.0, 8, "media/b.mp4"), (1.0, 8, "media/a.mp4")]), 8);
    assert_eq!(paths(&plan), ["media/a.mp4", "media/b.mp4"]);
}

#[test]
fn a_single_huge_file_covers_any_need() {
    let plan = evict_plan(files(&[(5.0, 1 << 30, "media/big.mp4"), (1.0, 4, "proxies/tiny.mp4")]), 999);
    assert_eq!(paths(&plan), ["proxies/tiny.mp4", "media/big.mp4"]);
}

#[test]
fn a_max_need_takes_everything() {
    let plan = evict_plan(files(&[(1.0, 1, "media/a"), (2.0, 2, "cloud-proxies/b"), (3.0, 3, "proxies/c")]), u64::MAX);
    assert_eq!(plan.len(), 3, "the saturating target keeps the whole cache on the menu");
}

#[test]
fn no_candidates_means_no_plan() {
    assert!(evict_plan(Vec::new(), 1 << 20).is_empty());
}
