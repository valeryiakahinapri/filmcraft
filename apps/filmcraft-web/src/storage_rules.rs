//! The storage rules that decide what the browser's quota pressure evicts (so they are tested
//! natively in `tests/it/storage_rules.rs`; the OPFS glue that carries the plan out lives in
//! `opfs.rs`).
//!
//! When a write hits the browser's `QuotaExceededError`, the oldest cached media and proxy files
//! are removed until the write (plus a headroom, so the next write does not hit the same wall)
//! fits again. `recovery/` — the unsaved work — is never a candidate: the plan only ever sees the
//! re-obtainable caches (`opfs::evictable` lists `media/`, `proxies/` and `cloud-proxies/`), a
//! rule the caller owns and this plan trusts.

/// Cached files are evicted to free the write's own size plus this much: the browser's quota
/// accounting lags the files, and the next write should not hit the same wall and evict again
/// right away.
pub const EVICT_HEADROOM: u64 = 4 << 20;

/// Which cached files to remove to free `needed` bytes: oldest first (by last modified, then by
/// path so equal timestamps are deterministic), stopping as soon as the need plus
/// [`EVICT_HEADROOM`] is covered. Returns the paths with their sizes, in removal order.
///
/// `needed` is clamped at `u64::MAX` by the caller that wants everything gone
/// (`filmcraft.storage.evict()`): the target saturates and the plan takes every file.
pub fn evict_plan(files: Vec<(f64, u64, String)>, needed: u64) -> Vec<(String, u64)> {
    let target = needed.saturating_add(EVICT_HEADROOM);
    let mut candidates = files;
    candidates.sort_by(|a, b| a.0.total_cmp(&b.0).then_with(|| a.2.cmp(&b.2)));
    let mut freed = 0u64;
    let mut plan = Vec::new();
    for (_, size, rel) in candidates {
        if freed >= target {
            break;
        }
        freed = freed.saturating_add(size);
        plan.push((rel, size));
    }
    plan
}
