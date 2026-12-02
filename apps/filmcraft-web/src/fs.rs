//! Browser-backed host services: a virtual file table and the engine's [`Services`].
//!
//! - Media the user opens (`<input type=file>`, drag-and-drop, File System Access pickers, files
//!   kept in OPFS) are registered as `File`/`Blob` entries under a virtual path (`/files/<name>`).
//!   They are never copied whole: [`BlobReader`] serves the demuxers' range reads from a cache of
//!   1 MiB chunks (LRU, [`CACHE_BUDGET`]), fetched asynchronously with `Blob.slice().arrayBuffer()`.
//!   A read whose chunks are not cached yet starts the fetch (plus read-ahead) and fails with
//!   `WouldBlock`, marking [`filmcraft_media::pending`]: the frame server and imports retry once
//!   the bytes have arrived (the repaint hook wakes the UI).
//! - Files the app writes (saved projects, exports, captions) are kept in memory under their
//!   path and offered as a browser download; paths under `/opfs/` are written to the Origin
//!   Private File System instead (auto-save / crash recovery).

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::io;
use std::rc::Rc;
use std::sync::Arc;

use filmcraft_engine::Services;
use filmcraft_media::reader::{ByteReader, MemReader, SharedReader};
use wasm_bindgen::{JsCast, JsValue};
use wasm_bindgen_futures::JsFuture;

/// Chunk size of Blob range reads.
pub const CHUNK: u64 = 1 << 20;
/// Chunks fetched past the end of a read (sequential playback, demuxer scans).
const READ_AHEAD: u64 = 3;
/// Bytes of cached chunks kept (least recently used evicted).
pub const CACHE_BUDGET: usize = 384 << 20;
/// Largest Blob `read_file` will load whole (captions, interchange documents, projects).
const WHOLE_FILE_MAX: u64 = 256 << 20;

enum Entry {
    Blob {
        id: u32,
        size: u64,
    },
    /// A remote URL served through the same chunk cache with HTTP `Range` reads: cloud sources
    /// streamed instead of downloaded whole (same `BlobReader`, another chunk fetcher).
    Url {
        id: u32,
        size: u64,
    },
    Mem(Arc<[u8]>),
}

#[derive(Default)]
struct Fs {
    entries: HashMap<String, Entry>,
    blobs: HashMap<u32, web_sys::Blob>,
    urls: HashMap<u32, (String, u64)>,
    next_id: u32,
    chunks: HashMap<(u32, u64), (Arc<[u8]>, u64)>,
    bytes: usize,
    clock: u64,
    inflight: HashSet<(u32, u64)>,
    failed: HashMap<(u32, u64), String>,
    /// Called when fetched bytes arrive (repaint the UI so pending frames are retried).
    on_data: Option<Rc<dyn Fn()>>,
    /// Called after a file was written (path, bytes): the app offers it as a download.
    on_write: Option<Rc<dyn Fn(&str, &[u8])>>,
}

thread_local! {
    static FS: RefCell<Fs> = RefCell::new(Fs::default());
    static DOWNLOADS: RefCell<crate::download_pacing::Pacer> = RefCell::new(crate::download_pacing::Pacer::default());
}

/// Wake-up hook for arriving data.
pub fn set_on_data(f: impl Fn() + 'static) {
    FS.with(|fs| fs.borrow_mut().on_data = Some(Rc::new(f)));
}

/// Hook for written files (downloads).
pub fn set_on_write(f: impl Fn(&str, &[u8]) + 'static) {
    FS.with(|fs| fs.borrow_mut().on_write = Some(Rc::new(f)));
}

fn file_name(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// Register a browser `File` (or named `Blob`) at an unused virtual path; collisions get numbered names.
/// Name + size do not identify content: replacing an occupied path changes every project item referencing it.
pub fn register_blob(name: &str, blob: web_sys::Blob) -> String {
    let size = blob.size() as u64;
    let clean: String = name.chars().map(|c| if c == '/' || c == '\\' { '_' } else { c }).collect();
    FS.with(|fs| {
        let mut fs = fs.borrow_mut();
        let (stem, ext) = match clean.rfind('.') {
            Some(i) if i > 0 => (clean[..i].to_string(), clean[i..].to_string()),
            _ => (clean.clone(), String::new()),
        };
        let mut n = 1;
        let path = loop {
            let p = if n == 1 { format!("/files/{clean}") } else { format!("/files/{stem} ({n}){ext}") };
            if !fs.entries.contains_key(&p) {
                break p;
            }
            n += 1;
        };
        let id = fs.next_id;
        fs.next_id += 1;
        fs.blobs.insert(id, blob);
        fs.entries.insert(path.clone(), Entry::Blob { id, size });
        fs.recount();
        path
    })
}

/// Put bytes at a path (no download).
pub fn put(path: &str, data: Vec<u8>) {
    FS.with(|fs| fs.borrow_mut().entries.insert(path.to_string(), Entry::Mem(data.into())));
}

/// Register a browser Blob at an exact virtual path (recovery: the `/proxies/` files a recovered
/// project references), replacing whatever the path held.
pub fn put_blob(path: &str, blob: web_sys::Blob) {
    let size = blob.size() as u64;
    FS.with(|fs| {
        let mut fs = fs.borrow_mut();
        let id = fs.next_id;
        fs.next_id += 1;
        fs.blobs.insert(id, blob);
        fs.entries.insert(path.to_string(), Entry::Blob { id, size });
        fs.recount();
    });
}

/// Whether a virtual path is registered.
pub fn exists(path: &str) -> bool {
    FS.with(|fs| fs.borrow().entries.contains_key(path))
}

/// Remove one virtual file (a stale generated proxy); its cached chunks go with it.
pub fn remove(path: &str) {
    FS.with(|fs| {
        let mut fs = fs.borrow_mut();
        match fs.entries.remove(path) {
            Some(Entry::Blob { id, .. }) | Some(Entry::Url { id, .. }) => {
                fs.blobs.remove(&id);
                fs.urls.remove(&id);
                fs.chunks.retain(|(entry_id, _), _| *entry_id != id);
                fs.failed.retain(|(entry_id, _), _| *entry_id != id);
                fs.inflight.retain(|(entry_id, _)| *entry_id != id);
            }
            _ => {}
        }
        fs.recount();
    });
}

/// Register a remote URL at an unused virtual path, *streamed*: reads are served from the chunk
/// cache over HTTP `Range` requests, so a full-resolution cloud source plays without downloading
/// it whole. Probes `Range: bytes=0-0` first: `Err` when the server does not answer `206` (then
/// the caller downloads the source instead, as [`register_blob`] takes over).
pub async fn register_url(name: &str, url: &str) -> Result<String, String> {
    let w = web_sys::window().ok_or("no window")?;
    let headers = web_sys::Headers::new().map_err(|e| format!("{e:?}"))?;
    headers.set("Range", "bytes=0-0").map_err(|e| format!("{e:?}"))?;
    let init = web_sys::RequestInit::new();
    init.set_method("GET");
    init.set_headers(&headers);
    let resp: web_sys::Response =
        JsFuture::from(w.fetch_with_str_and_init(url, &init)).await.map_err(|e| format!("{url}: {e:?}"))?.dyn_into().map_err(|e| format!("{e:?}"))?;
    if !resp.ok() {
        return Err(format!("{url}: HTTP {}", resp.status()));
    }
    if resp.status() != 206 {
        return Err(format!("{url} does not serve byte ranges (HTTP {})", resp.status()));
    }
    // "bytes 0-0/12345": the whole size, from the content-range of the one-byte probe
    let total = resp
        .headers()
        .get("Content-Range")
        .ok()
        .flatten()
        .ok_or_else(|| format!("{url} sent no Content-Range"))?
        .rsplit('/')
        .next()
        .and_then(|s| s.parse::<u64>().ok())
        .ok_or_else(|| format!("{url} sent an unreadable Content-Range"))?;
    let clean: String = name.chars().map(|c| if c == '/' || c == '\\' { '_' } else { c }).collect();
    Ok(FS.with(|fs| {
        let mut fs = fs.borrow_mut();
        let (stem, ext) = match clean.rfind('.') {
            Some(i) if i > 0 => (clean[..i].to_string(), clean[i..].to_string()),
            _ => (clean.clone(), String::new()),
        };
        let mut n = 1;
        let path = loop {
            let p = if n == 1 { format!("/files/{clean}") } else { format!("/files/{stem} ({n}){ext}") };
            if !fs.entries.contains_key(&p) {
                break p;
            }
            n += 1;
        };
        let id = fs.next_id;
        fs.next_id += 1;
        fs.urls.insert(id, (url.to_string(), total));
        fs.entries.insert(path.clone(), Entry::Url { id, size: total });
        path
    }))
}

/// Remove a host-owned virtual subtree and any cached Blob data below it.
pub fn remove_prefix(prefix: &str) {
    FS.with(|fs| {
        let mut fs = fs.borrow_mut();
        let paths: Vec<String> = fs.entries.keys().filter(|path| path.starts_with(prefix)).cloned().collect();
        for path in paths {
            match fs.entries.remove(&path) {
                Some(Entry::Blob { id, .. }) | Some(Entry::Url { id, .. }) => {
                    fs.blobs.remove(&id);
                    fs.urls.remove(&id);
                    fs.chunks.retain(|(entry_id, _), _| *entry_id != id);
                    fs.failed.retain(|(entry_id, _), _| *entry_id != id);
                    fs.inflight.retain(|(entry_id, _)| *entry_id != id);
                }
                _ => {}
            }
        }
        fs.recount();
    });
}

/// The in-memory bytes written at `path` (saved projects and exports are held here; host mode
/// hands them to the host at the next frame instead of downloading them). Blob entries — opened
/// media — are never written, only registered, so a written path is always in memory.
pub fn mem_bytes(path: &str) -> Option<Arc<[u8]>> {
    FS.with(|fs| match fs.borrow().entries.get(path) {
        Some(Entry::Mem(b)) => Some(b.clone()),
        _ => None,
    })
}

/// (path, size, kind) of every file.
pub fn list() -> Vec<(String, u64, &'static str)> {
    FS.with(|fs| {
        let fs = fs.borrow();
        let mut v: Vec<_> = fs
            .entries
            .iter()
            .map(|(p, e)| match e {
                Entry::Blob { size, .. } | Entry::Url { size, .. } => (p.clone(), *size, "blob"),
                Entry::Mem(b) => (p.clone(), b.len() as u64, "memory"),
            })
            .collect();
        v.sort();
        v
    })
}

/// The browser `Blob` behind a path (in-memory files are wrapped in a new Blob).
pub fn blob(path: &str) -> Option<web_sys::Blob> {
    FS.with(|fs| {
        let fs = fs.borrow();
        match fs.entries.get(path)? {
            Entry::Blob { id, .. } => fs.blobs.get(id).cloned(),
            // a streamed URL has no Blob behind it (its bytes come over HTTP as asked for)
            Entry::Url { .. } => None,
            Entry::Mem(b) => bytes_to_blob(b, "application/octet-stream").ok(),
        }
    })
}

pub fn bytes_to_blob(b: &[u8], mime: &str) -> Result<web_sys::Blob, wasm_bindgen::JsValue> {
    let arr = js_sys::Array::new();
    arr.push(&js_sys::Uint8Array::from(b));
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    web_sys::Blob::new_with_u8_array_sequence_and_options(&arr, &opts)
}

/// Fetches still running.
pub fn inflight() -> usize {
    FS.with(|fs| fs.borrow().inflight.len())
}

/// Wait until no fetch is running.
pub async fn idle() {
    while inflight() > 0 {
        sleep(4).await;
    }
}

/// Resolve after `ms` milliseconds.
pub async fn sleep(ms: i32) {
    let p = js_sys::Promise::new(&mut |resolve, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&resolve, ms);
        }
    });
    let _ = JsFuture::from(p).await;
}

/// Load `[a, b)` of a registered Blob into the chunk cache (import prewarm: container index).
pub async fn prefetch(path: &str, a: u64, b: u64) {
    let Some((id, size)) = FS.with(|fs| match fs.borrow().entries.get(path) {
        Some(Entry::Blob { id, size }) | Some(Entry::Url { id, size }) => Some((*id, *size)),
        _ => None,
    }) else {
        return;
    };
    let (c0, c1) = (a / CHUNK, b.min(size).div_ceil(CHUNK));
    for c in c0..c1 {
        request(id, c);
        // keep a bounded number of reads in flight
        while inflight() >= 8 {
            sleep(2).await;
        }
    }
    idle().await;
}

impl Fs {
    fn recount(&mut self) {
        self.bytes = self.chunks.values().map(|(d, _)| d.len()).sum();
    }

    fn evict(&mut self) {
        if self.bytes <= CACHE_BUDGET {
            return;
        }
        let mut all: Vec<((u32, u64), u64, usize)> = self.chunks.iter().map(|(k, (d, t))| (*k, *t, d.len())).collect();
        all.sort_unstable_by_key(|x| x.1);
        for (k, _, n) in all {
            if self.bytes <= CACHE_BUDGET * 9 / 10 {
                break;
            }
            self.chunks.remove(&k);
            self.bytes -= n;
        }
    }
}

/// Start fetching chunk `c` of entry `id` (a Blob or a URL) unless it is cached or already on its way.
fn request(id: u32, c: u64) {
    let source = FS.with(|fs| {
        let mut fs = fs.borrow_mut();
        if fs.chunks.contains_key(&(id, c)) || fs.inflight.contains(&(id, c)) {
            return None;
        }
        fs.failed.remove(&(id, c));
        fs.inflight.insert((id, c));
        // where this entry's bytes come from: a local Blob, or a remote URL by byte range
        match fs.blobs.get(&id).cloned() {
            Some(blob) => {
                let size = blob.size() as u64;
                Some(ChunkSource::Blob(blob, size))
            }
            None => fs.urls.get(&id).cloned().map(|(url, size)| ChunkSource::Url(url, size)),
        }
    });
    let Some(source) = source else { return };
    let (a, b) = match &source {
        ChunkSource::Blob(_, size) => (c * CHUNK, ((c + 1) * CHUNK).min(*size)),
        ChunkSource::Url(_, size) => (c * CHUNK, ((c + 1) * CHUNK).min(*size)),
    };
    if a >= b {
        // a zero-size tail ask: nothing to fetch
        FS.with(|fs| {
            fs.borrow_mut().inflight.remove(&(id, c));
        });
        return;
    }
    match source {
        ChunkSource::Blob(blob, _) => {
            let fut = blob.slice_with_f64_and_f64(a as f64, b as f64).map(|s| JsFuture::from(s.array_buffer()));
            wasm_bindgen_futures::spawn_local(async move {
                let r = match fut {
                    Ok(f) => f.await.map(|buf| js_sys::Uint8Array::new(&buf).to_vec()),
                    Err(e) => Err(e),
                };
                deliver(id, c, r);
            });
        }
        ChunkSource::Url(url, _) => {
            wasm_bindgen_futures::spawn_local(async move {
                let r = fetch_range(&url, a, b).await;
                deliver(id, c, r);
            });
        }
    }
}

/// Where a chunk comes from: a local Blob (with its size), or a remote URL (and its size).
enum ChunkSource {
    Blob(web_sys::Blob, u64),
    Url(String, u64),
}

/// One ranged GET, as the chunk cache's asynchronous fetcher for URL entries.
async fn fetch_range(url: &str, a: u64, b: u64) -> Result<Vec<u8>, JsValue> {
    let w = web_sys::window().ok_or("no window")?;
    let headers = web_sys::Headers::new()?;
    headers.set("Range", &format!("bytes={}-{}", a, b - 1))?;
    let init = web_sys::RequestInit::new();
    init.set_method("GET");
    init.set_headers(&headers);
    let resp: web_sys::Response = JsFuture::from(w.fetch_with_str_and_init(url, &init)).await?.dyn_into()?;
    // 206 is the only good answer to a range; a 200 would be the whole file for one chunk
    if resp.status() != 206 {
        return Err(format!("{url}: HTTP {} (expected 206 Partial Content)", resp.status()).into());
    }
    let buf = JsFuture::from(resp.array_buffer()?).await?;
    Ok(js_sys::Uint8Array::new(&buf).to_vec())
}

/// A fetched chunk lands in the cache (shared by Blob and URL fetchers), or its failure is noted.
fn deliver(id: u32, c: u64, r: Result<Vec<u8>, JsValue>) {
    let wake = FS.with(|fs| {
        let mut fs = fs.borrow_mut();
        fs.inflight.remove(&(id, c));
        // an entry replaced or dropped meanwhile: discard
        let live = fs.blobs.contains_key(&id) || fs.urls.contains_key(&id);
        if live {
            match r {
                Ok(v) => {
                    fs.clock += 1;
                    let t = fs.clock;
                    fs.bytes += v.len();
                    fs.chunks.insert((id, c), (v.into(), t));
                    fs.evict();
                }
                Err(e) => {
                    fs.failed.insert((id, c), format!("{e:?}"));
                }
            }
        }
        fs.on_data.clone()
    });
    if let Some(w) = wake {
        w();
    }
}

/// Random-access reads of a registered Blob through the chunk cache.
pub struct BlobReader {
    id: u32,
    size: u64,
}

impl ByteReader for BlobReader {
    fn len(&self) -> u64 {
        self.size
    }
    fn read_at(&self, offset: u64, buf: &mut [u8]) -> io::Result<()> {
        if buf.is_empty() {
            return Ok(());
        }
        let end = offset
            .checked_add(buf.len() as u64)
            .filter(|e| *e <= self.size)
            .ok_or_else(|| io::Error::new(io::ErrorKind::UnexpectedEof, "read past end of file"))?;
        let (c0, c1) = (offset / CHUNK, (end - 1) / CHUNK);
        let last = (self.size.max(1) - 1) / CHUNK;
        let missing: Vec<u64> = FS.with(|fs| {
            let fs = fs.borrow();
            (c0..=c1).filter(|c| !fs.chunks.contains_key(&(self.id, *c))).collect()
        });
        if let Some(e) = FS.with(|fs| missing.iter().find_map(|c| fs.borrow().failed.get(&(self.id, *c)).cloned())) {
            return Err(io::Error::other(format!("file read failed: {e}")));
        }
        if !missing.is_empty() {
            for c in missing.iter().copied().chain(c1 + 1..=(c1 + READ_AHEAD).min(last)) {
                request(self.id, c);
            }
            return Err(filmcraft_media::pending::would_block());
        }
        let complete = FS.with(|fs| {
            let mut fs = fs.borrow_mut();
            fs.clock += 1;
            let t = fs.clock;
            let mut pos = 0usize;
            for c in c0..=c1 {
                // Present (checked above); evicted in between would be a bug, reported as an error.
                let Some((d, used)) = fs.chunks.get_mut(&(self.id, c)) else { return false };
                *used = t;
                let a = if c == c0 { (offset - c * CHUNK) as usize } else { 0 };
                let n = (d.len() - a).min(buf.len() - pos);
                buf[pos..pos + n].copy_from_slice(&d[a..a + n]);
                pos += n;
            }
            true
        });
        if !complete {
            return Err(filmcraft_media::pending::would_block());
        }
        // read-ahead for sequential access
        for c in c1 + 1..=(c1 + READ_AHEAD).min(last) {
            request(self.id, c);
        }
        Ok(())
    }
}

fn not_found(path: &str) -> io::Error {
    io::Error::new(io::ErrorKind::NotFound, format!("{path}: not found (files from an earlier browser session must be imported again)"))
}

/// The engine's host services on the web.
pub struct WebServices;

impl WebServices {
    fn entry_reader(path: &str) -> io::Result<SharedReader> {
        FS.with(|fs| match fs.borrow().entries.get(path) {
            Some(Entry::Blob { id, size }) | Some(Entry::Url { id, size }) => Ok(Arc::new(BlobReader { id: *id, size: *size }) as SharedReader),
            Some(Entry::Mem(b)) => Ok(Arc::new(MemReader(b.clone())) as SharedReader),
            None => Err(not_found(path)),
        })
    }
}

impl Services for WebServices {
    fn read_file(&self, path: &str) -> io::Result<Vec<u8>> {
        let r = Self::entry_reader(path)?;
        if r.len() > WHOLE_FILE_MAX {
            return Err(io::Error::other(format!("{path}: too large to read whole in the browser")));
        }
        filmcraft_media::reader::read_range(&*r, 0, r.len() as usize)
    }

    fn read_file_bounded(&self, path: &str, max: u64) -> io::Result<Vec<u8>> {
        let r = Self::entry_reader(path)?;
        let len = r.len();
        if len > max {
            return Err(io::Error::new(io::ErrorKind::InvalidData, format!("{path}: {len} bytes is over the {max} byte limit")));
        }
        if len > WHOLE_FILE_MAX {
            return Err(io::Error::other(format!("{path}: too large to read whole in the browser")));
        }
        filmcraft_media::reader::read_range(&*r, 0, len as usize)
    }

    fn write_file(&self, path: &str, data: &[u8]) -> io::Result<()> {
        if let Some(rel) = path.strip_prefix("/opfs/") {
            crate::opfs::write(rel.to_string(), data.to_vec());
        }
        // A generated proxy (media.createProxies on this build) lands in the file table for this
        // session and is mirrored into OPFS, so a recovered project's `/proxies/` references
        // resolve after a reload; it is never offered as a download.
        if let Some(name) = path.strip_prefix("/proxies/")
            && !name.is_empty()
            && crate::opfs::available()
        {
            crate::opfs::write(format!("proxies/{name}"), data.to_vec());
        }
        let hook = FS.with(|fs| {
            let mut fs = fs.borrow_mut();
            fs.entries.insert(path.to_string(), Entry::Mem(Arc::from(data)));
            fs.on_write.clone()
        });
        // Files under `/bridge/` belong to a headless `FilmCraftBridge` session: keep them in the
        // virtual file table (the bridge reads them back with `readFile`) but never offer them as
        // browser downloads or hand them to an embedding host — only the visible app's own writes
        // go to `on_write`. Generated proxies under `/proxies/` are the same: internal files.
        if !path.starts_with("/opfs/")
            && !path.starts_with("/bridge/")
            && !path.starts_with("/proxies/")
            && let Some(h) = hook
        {
            h(path, data);
        }
        Ok(())
    }

    fn write_file_new(&self, path: &str, data: &[u8]) -> io::Result<()> {
        if path.starts_with("/opfs/") {
            return Err(io::Error::new(io::ErrorKind::Unsupported, "exclusive OPFS writes are unavailable"));
        }
        let hook = FS.with(|fs| {
            let mut fs = fs.borrow_mut();
            if fs.entries.contains_key(path) {
                return Err(io::Error::from(io::ErrorKind::AlreadyExists));
            }
            fs.entries.insert(path.to_owned(), Entry::Mem(Arc::from(data)));
            Ok(fs.on_write.clone())
        })?;
        // Same headless-bridge rule as `write_file`: `/bridge/` writes stay in the file table.
        if !path.starts_with("/bridge/")
            && let Some(h) = hook
        {
            h(path, data);
        }
        Ok(())
    }

    fn file_size(&self, path: &str) -> io::Result<u64> {
        Self::entry_reader(path).map(|r| r.len())
    }

    fn read_range(&self, path: &str, offset: u64, len: usize) -> io::Result<Vec<u8>> {
        filmcraft_media::reader::read_range(&*Self::entry_reader(path)?, offset, len)
    }

    fn reader(&self, path: &str) -> Option<io::Result<SharedReader>> {
        Some(Self::entry_reader(path))
    }

    fn export_in_memory(&self) -> bool {
        true
    }

    /// The Media Browser lists the virtual file table: picked and dropped files under `/files`.
    fn list_entries(&self, dir: &str) -> Option<io::Result<Vec<filmcraft_engine::media_browser::DirEntry>>> {
        use filmcraft_engine::media_browser::DirEntry;
        let prefix = if dir.ends_with('/') { dir.to_string() } else { format!("{dir}/") };
        let out = FS.with(|fs| {
            let fs = fs.borrow();
            let mut dirs: Vec<String> = Vec::new();
            let mut files = Vec::new();
            for (path, e) in &fs.entries {
                let Some(rest) = path.strip_prefix(&prefix) else { continue };
                match rest.split_once('/') {
                    Some((d, _)) if !d.is_empty() => {
                        if !dirs.iter().any(|x| x == d) {
                            dirs.push(d.to_string());
                        }
                    }
                    Some(_) => {}
                    None => {
                        let size = match e {
                            Entry::Blob { size, .. } | Entry::Url { size, .. } => *size,
                            Entry::Mem(b) => b.len() as u64,
                        };
                        files.push(DirEntry { name: rest.to_string(), is_dir: false, size: Some(size), modified: None });
                    }
                }
            }
            let mut v: Vec<DirEntry> = dirs.into_iter().map(|name| DirEntry { name, is_dir: true, ..Default::default() }).collect();
            v.extend(files);
            v
        });
        Some(Ok(out))
    }

    fn home_dir(&self) -> Option<String> {
        Some("/files".into())
    }
}

thread_local! {
    static DOWNLOAD_CLOCK: web_time::Instant = web_time::Instant::now();
}

/// Offer bytes as a browser download named `name`. Downloads are clicked at least
/// [`crate::download_pacing::GAP_MS`] apart: Chrome drops a burst of them (#378).
pub fn download(name: &str, data: &[u8]) -> Result<(), wasm_bindgen::JsValue> {
    let doc = web_sys::window().and_then(|w| w.document()).ok_or("no document")?;
    let blob = bytes_to_blob(data, "application/octet-stream")?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let a: web_sys::HtmlAnchorElement = doc.create_element("a")?.dyn_into()?;
    a.set_href(&url);
    a.set_download(file_name(name));
    a.style().set_property("display", "none")?;
    let now_ms = DOWNLOAD_CLOCK.with(|clock| clock.elapsed().as_secs_f64() * 1000.0);
    let delay = DOWNLOADS.with(|d| d.borrow_mut().reserve(now_ms));
    let name = name.to_owned();
    wasm_bindgen_futures::spawn_local(async move {
        if delay > 0.0 {
            sleep(delay as i32).await;
        }
        let clicked = match doc.body() {
            Some(body) => body.append_child(&a).map(|_| a.click()),
            None => Err("no body".into()),
        };
        a.remove();
        if let Err(e) = clicked {
            log::warn!("download {name}: {e:?}");
        }
        sleep(60_000).await;
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    Ok(())
}

#[cfg(test)]
mod exclusive_write_tests {
    use super::*;

    #[test]
    fn removing_virtual_subtree_does_not_remove_sibling_prefixes() {
        let owned = "/bridge/17/file";
        let sibling = "/bridge/170/file";
        FS.with(|fs| {
            let mut fs = fs.borrow_mut();
            fs.entries.insert(owned.into(), Entry::Mem(Arc::from(&b"owned"[..])));
            fs.entries.insert(sibling.into(), Entry::Mem(Arc::from(&b"sibling"[..])));
        });
        remove_prefix("/bridge/17/");
        assert!(mem_bytes(owned).is_none());
        assert_eq!(&*mem_bytes(sibling).unwrap_or_default(), b"sibling");
        FS.with(|fs| {
            fs.borrow_mut().entries.remove(sibling);
        });
    }

    #[test]
    fn virtual_file_creation_is_exclusive_and_opfs_fails_closed() {
        let host = WebServices;
        let existing = "/files/collision-test.wav";
        let fresh = "/files/new-extraction-test.wav";
        FS.with(|fs| {
            let mut fs = fs.borrow_mut();
            fs.on_write = None;
            fs.entries.insert(existing.into(), Entry::Mem(Arc::from(&b"original"[..])));
            fs.entries.remove(fresh);
        });
        assert_eq!(host.write_file_new(existing, b"replacement").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(host.read_file(existing).unwrap(), b"original");
        host.write_file_new(fresh, b"new").unwrap();
        assert_eq!(host.read_file(fresh).unwrap(), b"new");
        assert_eq!(host.write_file_new(fresh, b"again").unwrap_err().kind(), io::ErrorKind::AlreadyExists);
        assert_eq!(host.write_file_new("/opfs/media/new.wav", b"new").unwrap_err().kind(), io::ErrorKind::Unsupported);
        FS.with(|fs| {
            let mut fs = fs.borrow_mut();
            fs.entries.remove(existing);
            fs.entries.remove(fresh);
        });
    }
}
