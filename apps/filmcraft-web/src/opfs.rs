//! Origin Private File System (OPFS): auto-save / crash recovery and the media copies that let a
//! recovered project find its media after a reload.
//!
//! Writes are queued and coalesced per path (the newest bytes win) and run one at a time.

use std::cell::RefCell;
use std::collections::BTreeMap;

use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;
use web_sys::{FileSystemDirectoryHandle, FileSystemFileHandle};

/// Called with whether a queued write reached OPFS.
pub type Done = Box<dyn FnOnce(bool)>;

thread_local! {
    /// Pending writes per path (bytes and the callbacks of every write coalesced into them), and
    /// whether the writer task is running.
    static QUEUE: RefCell<(BTreeMap<String, (Vec<u8>, Vec<Done>)>, bool)> = const { RefCell::new((BTreeMap::new(), false)) };
}

/// Whether this browser has OPFS (`navigator.storage.getDirectory`).
pub fn available() -> bool {
    web_sys::window().is_some_and(|w| {
        let storage = js_sys::Reflect::get(&w.navigator(), &"storage".into()).unwrap_or(JsValue::UNDEFINED);
        !storage.is_undefined() && js_sys::Reflect::has(&storage, &"getDirectory".into()).unwrap_or(false)
    })
}

async fn root() -> Result<FileSystemDirectoryHandle, JsValue> {
    if !available() {
        return Err("OPFS not available".into());
    }
    let w = web_sys::window().ok_or("no window")?;
    JsFuture::from(w.navigator().storage().get_directory()).await?.dyn_into()
}

/// The directory holding `rel` (created when `create`) and the file name.
async fn parent(rel: &str, create: bool) -> Result<(FileSystemDirectoryHandle, String), JsValue> {
    let mut dir = root().await?;
    let parts: Vec<&str> = rel.split('/').filter(|p| !p.is_empty()).collect();
    let (name, dirs) = parts.split_last().ok_or("empty path")?;
    for d in dirs {
        let o = web_sys::FileSystemGetDirectoryOptions::new();
        o.set_create(create);
        dir = JsFuture::from(dir.get_directory_handle_with_options(d, &o)).await?.dyn_into()?;
    }
    Ok((dir, name.to_string()))
}

async fn file_handle(rel: &str, create: bool) -> Result<FileSystemFileHandle, JsValue> {
    let (dir, name) = parent(rel, create).await?;
    let o = web_sys::FileSystemGetFileOptions::new();
    o.set_create(create);
    JsFuture::from(dir.get_file_handle_with_options(&name, &o)).await?.dyn_into()
}

async fn write_now(rel: &str, data: &[u8]) -> Result<(), JsValue> {
    let r = write_once(rel, data).await;
    if is_quota_error(&r) {
        // Out of browser storage: drop the oldest cached media and proxies (never `recovery/`,
        // the unsaved work), then try the write again before giving up on it.
        let freed = make_room(u64::try_from(data.len()).unwrap_or(0)).await;
        notice_eviction(&freed, rel);
        return write_once(rel, data).await;
    }
    r
}

/// Tell the user the quota eviction removed something they may still want: the write went
/// through, but a file that a reloaded project would look for is gone, so it must be re-imported
/// (or re-fetched from the cloud workspace). Quiet when nothing was removed.
fn notice_eviction(freed: &(u32, u64), rel: &str) {
    if freed.0 == 0 {
        return;
    }
    log::info!("OPFS quota: evicted {} cached file(s) ({:.1} MiB) for {rel}", freed.0, freed.1 as f64 / (1024.0 * 1024.0));
    let (files, mib) = (freed.0, freed.1 as f64 / (1024.0 * 1024.0));
    crate::post(move |app, _| {
        app.app.status(format!(
            "Browser storage ran out; removed {files} older cached media file(s) ({mib:.1} MiB) to keep going — re-import anything a reloaded project still needs"
        ));
    });
}

async fn write_once(rel: &str, data: &[u8]) -> Result<(), JsValue> {
    let fh = file_handle(rel, true).await?;
    let w: web_sys::FileSystemWritableFileStream = JsFuture::from(fh.create_writable()).await?.dyn_into()?;
    JsFuture::from(w.write_with_u8_array(data)?).await?;
    JsFuture::from(w.close()).await?;
    Ok(())
}

/// Whether an OPFS error is the browser saying the storage quota is exhausted.
fn is_quota_error(r: &Result<(), JsValue>) -> bool {
    let Err(e) = r else { return false };
    let name = js_sys::Reflect::get(e, &"name".into()).ok().and_then(|v| v.as_string()).unwrap_or_default();
    let msg = js_sys::Reflect::get(e, &"message".into()).ok().and_then(|v| v.as_string()).unwrap_or_default();
    name == "QuotaExceededError" || msg.to_ascii_lowercase().contains("quota")
}

/// Cached content that may be dropped when the quota is exhausted, with how stale it is:
/// imported-media copies, the browser's own generated proxies and cloud proxies (all
/// re-obtainable), never `recovery/`.
async fn evictable() -> Vec<(f64, u64, String)> {
    // (last modified, size, rel path)
    let mut out = Vec::new();
    for dir in ["media", "proxies", "cloud-proxies"] {
        for (name, f) in files_in(dir).await {
            out.push((f.last_modified(), f.size() as u64, format!("{dir}/{name}")));
        }
    }
    out
}

/// Free at least `needed` bytes by removing the oldest cached media and proxies. Which files go
/// and when the removal stops is the pure, natively-tested [`crate::storage_rules::evict_plan`]
/// (oldest first, the write's size plus [`crate::storage_rules::EVICT_HEADROOM`]); files touched
/// this session are the freshest, so oldest-first keeps the project in use alive. Returns
/// (files removed, bytes removed).
pub async fn make_room(needed: u64) -> (u32, u64) {
    let plan = crate::storage_rules::evict_plan(evictable().await, needed);
    let mut removed = 0u32;
    let mut freed = 0u64;
    for (rel, size) in plan {
        remove(&rel).await;
        EVICTED.with(|e| {
            e.0.set(e.0.get().saturating_add(1));
            e.1.set(e.1.get().saturating_add(size));
        });
        removed += 1;
        freed = freed.saturating_add(size);
    }
    (removed, freed)
}

thread_local! {
    /// (files, bytes) evicted to stay inside the browser's quota.
    static EVICTED: (std::cell::Cell<u32>, std::cell::Cell<u64>) = const { (std::cell::Cell::new(0), std::cell::Cell::new(0)) };
}

/// What eviction has thrown out so far (this session).
pub fn evicted() -> (u32, u64) {
    EVICTED.with(|e| (e.0.get(), e.1.get()))
}

/// Queue a write of `data` to `rel` (relative to the OPFS root).
pub fn write(rel: String, data: Vec<u8>) {
    write_then(rel, data, None);
}

/// [`write`], then call `done` with whether it succeeded. A write replaced by a newer one to the
/// same path reports the newer one's result.
pub fn write_then(rel: String, data: Vec<u8>, done: Option<Done>) {
    let start = QUEUE.with(|q| {
        let mut q = q.borrow_mut();
        let e = q.0.entry(rel).or_default();
        e.0 = data;
        e.1.extend(done);
        !std::mem::replace(&mut q.1, true)
    });
    if !start {
        return;
    }
    wasm_bindgen_futures::spawn_local(async {
        loop {
            let next = QUEUE.with(|q| {
                let mut q = q.borrow_mut();
                let k = q.0.keys().next().cloned();
                match k {
                    Some(k) => q.0.remove_entry(&k),
                    None => {
                        q.1 = false;
                        None
                    }
                }
            });
            let Some((rel, (data, done))) = next else { break };
            let r = write_now(&rel, &data).await;
            if let Err(e) = &r {
                log::warn!("OPFS write {rel}: {e:?}");
            }
            for d in done {
                d(r.is_ok());
            }
        }
    });
}

/// Read a file (None when missing).
pub async fn read(rel: &str) -> Option<Vec<u8>> {
    let fh = file_handle(rel, false).await.ok()?;
    let file: web_sys::File = JsFuture::from(fh.get_file()).await.ok()?.dyn_into().ok()?;
    let buf = JsFuture::from(file.array_buffer()).await.ok()?;
    Some(js_sys::Uint8Array::new(&buf).to_vec())
}

/// Remove a file (ignored when missing).
pub async fn remove(rel: &str) {
    if let Ok((dir, name)) = parent(rel, false).await {
        let _ = JsFuture::from(dir.remove_entry(&name)).await;
    }
}

/// Copy a Blob into OPFS (streamed by the browser, never through wasm memory). On a quota error
/// the oldest cached media and proxies are evicted and the copy retried once.
pub async fn store_blob(rel: &str, blob: &web_sys::Blob) -> Result<(), JsValue> {
    let r = store_blob_once(rel, blob).await;
    if is_quota_error(&r) {
        let freed = make_room(blob.size() as u64).await;
        notice_eviction(&freed, rel);
        return store_blob_once(rel, blob).await;
    }
    r
}

async fn store_blob_once(rel: &str, blob: &web_sys::Blob) -> Result<(), JsValue> {
    let fh = file_handle(rel, true).await?;
    let w: web_sys::FileSystemWritableFileStream = JsFuture::from(fh.create_writable()).await?.dyn_into()?;
    JsFuture::from(w.write_with_blob(blob)?).await?;
    JsFuture::from(w.close()).await?;
    Ok(())
}

/// The files in an OPFS directory: (name, File).
pub async fn files_in(dir_rel: &str) -> Vec<(String, web_sys::File)> {
    let mut out = Vec::new();
    let Ok(dir) = (async {
        let mut d = root().await?;
        for p in dir_rel.split('/').filter(|p| !p.is_empty()) {
            d = JsFuture::from(d.get_directory_handle(p)).await?.dyn_into()?;
        }
        Ok::<_, JsValue>(d)
    })
    .await
    else {
        return out;
    };
    let it = dir.values();
    while let Ok(next) = it.next() {
        let Ok(r) = JsFuture::from(next).await else { break };
        let r: js_sys::IteratorNext = r.unchecked_into();
        if r.done() {
            break;
        }
        let Ok(h) = r.value().dyn_into::<FileSystemFileHandle>() else { continue };
        if let Ok(f) = JsFuture::from(h.get_file()).await
            && let Ok(f) = f.dyn_into::<web_sys::File>()
        {
            out.push((f.name(), f));
        }
    }
    out
}
