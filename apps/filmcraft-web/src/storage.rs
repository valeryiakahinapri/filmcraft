//! Local storage management: keep the browser's quota from breaking the app.
//!
//! The browser gives FilmCraft an OPFS quota it can shrink or exhaust at any time. The rules:
//!
//! - **Ask to persist** once at start-up (`navigator.storage.persist()`): without it the browser
//!   may evict *all* of OPFS under storage pressure; with it, FilmCraft's data survives and
//!   FilmCraft does the evicting itself.
//! - **Watch the quota** (`navigator.storage.estimate()`): `filmcraft.info().storage` and
//!   `filmcraft.storage.info()` report usage, quota and what eviction has thrown out, and a
//!   near-full quota warns the user once (older cached media will be evicted — [`crate::opfs`]
//!   does exactly that on a `QuotaExceededError`, oldest first, never `recovery/`).
//! - **Degrade, never break**: every OPFS write retries once after eviction; a write that still
//!   fails is reported through the write's `Done` callback (auto-save keeps its snapshot policy,
//!   media copies log and skip) instead of taking the app down. A quota that cannot hold the
//!   full-resolution media is why cloud sources can *stream* ([`crate::fs::register_url`])
//!   instead of downloading first.

use std::cell::{Cell, RefCell};
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;

thread_local! {
    /// The last estimate snapshot: (usage, quota) bytes.
    static ESTIMATE: Cell<(u64, u64)> = const { Cell::new((0, 0)) };
    /// Whether the near-full warning was shown (once per session).
    static WARNED: Cell<bool> = const { Cell::new(false) };
    /// The status surface `init` was handed, so later checks can warn through it too.
    static TOAST: RefCell<Option<Box<dyn Fn(String)>>> = const { RefCell::new(None) };
}

fn storage_manager() -> Option<web_sys::StorageManager> {
    let w = web_sys::window()?;
    let s = js_sys::Reflect::get(&w.navigator(), &"storage".into()).ok()?;
    s.dyn_into::<web_sys::StorageManager>().ok()
}

/// `navigator.storage.persist()`: best-effort, answered whenever the browser gets to it.
async fn persist() -> Option<bool> {
    let sm = storage_manager()?;
    let p = sm.persist().ok()?;
    JsFuture::from(p).await.ok().and_then(|v| v.as_bool())
}

/// `navigator.storage.persisted()`.
pub async fn persisted() -> Option<bool> {
    let sm = storage_manager()?;
    let p = sm.persisted().ok()?;
    JsFuture::from(p).await.ok().and_then(|v| v.as_bool())
}

/// Refresh `navigator.storage.estimate()` and report it; (usage, quota) in bytes.
pub async fn refresh_estimate() -> (u64, u64) {
    let Some(sm) = storage_manager() else { return ESTIMATE.with(Cell::get) };
    let Ok(p) = sm.estimate() else { return ESTIMATE.with(Cell::get) };
    let Ok(v) = JsFuture::from(p).await else { return ESTIMATE.with(Cell::get) };
    let n = |k: &str| js_sys::Reflect::get(&v, &k.into()).ok().and_then(|x| x.as_f64()).map(|x| x as u64).unwrap_or(0);
    let e = (n("usage"), n("quota").max(1));
    ESTIMATE.with(|s| s.set(e));
    e
}

/// Warn once when the quota is nearly full: what the app does about it (evicting older cached
/// media) is exactly what the message says. Returns the message the first time it applies.
fn near_full_warning(usage: u64, quota: u64) -> Option<String> {
    let near = quota > 0 && usage * 10 > quota * 9;
    if near && !WARNED.with(Cell::get) {
        WARNED.with(|w| w.set(true));
        let used = usage as f64 / (1024.0 * 1024.0);
        let total = quota as f64 / (1024.0 * 1024.0);
        return Some(format!("Browser storage is almost full ({used:.0} of {total:.0} MiB); older cached media will be removed to keep going"));
    }
    None
}

/// One storage snapshot, as `filmcraft.info().storage` and `filmcraft.storage.info()` report it.
pub fn info() -> serde_json::Value {
    let (usage, quota) = ESTIMATE.with(Cell::get);
    let (evicted_files, evicted_bytes) = crate::opfs::evicted();
    serde_json::json!({
        "opfs": crate::opfs::available(),
        "usage": usage,
        "quota": quota,
        "percent": if quota > 0 { usage as f64 / quota as f64 * 100.0 } else { 0.0 },
        "evictedFiles": evicted_files,
        "evictedBytes": evicted_bytes,
    })
}

/// Start-up: ask to persist, take the first estimate, and warn when the quota is nearly full.
/// `toast` carries the warning into the app's status surface and is kept for the later checks
/// ([`warn_if_near_full`]).
pub async fn init(toast: impl Fn(String) + 'static) {
    TOAST.with(|t| *t.borrow_mut() = Some(Box::new(toast)));
    let persisted = persist().await.unwrap_or(false);
    crate::set_info("storagePersisted", serde_json::json!(persisted));
    let (usage, quota) = refresh_estimate().await;
    if let Some(msg) = near_full_warning(usage, quota) {
        warn(msg);
    }
    crate::set_info("storage", info());
}

/// Show `msg` on the status surface `init` was handed (no-op before `init` ran).
fn warn(msg: String) {
    TOAST.with(|t| {
        if let Some(toast) = t.borrow().as_ref() {
            toast(msg);
        }
    });
}

/// Re-check the quota after a write that moves the needle — a prefetched cloud source or a kept
/// import copy can take the quota from roomy to nearly full without a reload ever seeing it.
/// Warns once, through the same surface as the start-up check.
pub async fn warn_if_near_full() {
    let (usage, quota) = refresh_estimate().await;
    if let Some(msg) = near_full_warning(usage, quota) {
        warn(msg);
    }
}

/// Refresh the estimate and return the snapshot (the `filmcraft.storage.info()` call).
pub async fn snapshot() -> serde_json::Value {
    refresh_estimate().await;
    info()
}

/// Drop every cached media and proxy copy (the `filmcraft.storage.evict()` escape hatch):
/// returns (files, bytes) removed. `recovery/` — unsaved work — is never touched.
pub async fn evict_cached() -> serde_json::Value {
    let (files, bytes) = crate::opfs::make_room(u64::MAX).await;
    let _ = refresh_estimate().await;
    serde_json::json!({"files": files, "bytes": bytes, "storage": info()})
}
