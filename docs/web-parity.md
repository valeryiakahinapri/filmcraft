# Native ↔ Web compatibility and gap list

How the wasm32 browser build (`apps/filmcraft-web`, served from `packaging/web`) compares with the
native builds (the desktop app and the headless `filmcraft-cli`), capability by capability, and
what a native *cloud backend* could and could not provide for the web build. The authoritative
how-it-works doc for the web shell is [`web.md`](web.md); this page is the parity inventory.

Statuses: **works** (parity) · **partial** (works with a substitute or limits) · **stub**
(compiles, degrades) · **missing** · **cloud** (a native backend can provide it remotely).

| # | Capability | Web | Notes |
|---|---|---|---|
| 1 | Project open/save (`.fcproj`) | partial | Opens from picker/drop/host/URL into the virtual FS; saves are offered as downloads or handed to the host. No Save-As folder browsing (`pick_save` synthesizes `/projects/<name>`). |
| 2 | File dialogs | partial | File System Access pickers where the browser has them, else `<input type=file>`; answers arrive asynchronously. No folder pickers (Link Media search, proxy / Project Manager destinations, Export Frame Browse answer *cancel*). |
| 3 | Media import | partial | Picked/dropped `File`s and URLs under `/files/<name>`; OPFS copies up to 4 GiB for recovery; container index prefetched. No arbitrary-path or directory discovery. |
| 4 | Random-access media reads | works | The same `ByteReader` contract as native: 1 MiB chunks, 384 MiB LRU, read-ahead, `WouldBlock` + `filmcraft_media::pending` retry protocol. Sources can be Blobs **or streamed URLs** (`fs::register_url`, HTTP `Range`). |
| 5 | Virtual directory listing (Media Browser) | partial | Lists the virtual file table only; no volumes, no network homes. |
| 6 | Auto-save / crash recovery | partial | OPFS snapshot every 5 s while dirty + media copies; subject to the browser quota (see storage, #31). Player visits skip it. |
| 7 | Atomic / exclusive writes | partial | `atomic_write_new` is unsupported on web (`/opfs/` exclusive create fails closed); the virtual table emulates `AlreadyExists` for import collisions. |
| 8 | Media file watching (relaunch) | stub | `start_media_scan` is a no-op; changed files on disk are not re-read. |
| 9 | Audio playback | partial | WebAudio `AudioWorklet`, mixed 250 ms ahead on the UI thread; the worklet clock is the playback master. No device/host enumeration (Settings ▸ Audio Hardware lists none); browsers suspend audio until the first gesture. |
| 10 | Audio scrubbing | stub | Disabled while scrubbing (no dedicated scrub stream); scrub previews are rate-limited and proxy-based instead. |
| 11 | Microphone capture / voice-over | missing | No `getUserMedia` input wired; the voice-over input is synthetic. **Cloud cannot help** — capture is local to the user's machine. |
| 12 | GPU compositing | partial | WebGPU-only (no WebGL backend in the build); CPU compositor fallback when the adapter lacks the caps. No adapter choice, no `--graphics`, no software step-down. |
| 13 | Off-screen GPU export renderer | cloud | `ExportRenderer` is native-only (browser GPU handles are not `Send`); local exports render on the CPU. A cloud render runs on the cloud host's GPU compositor. |
| 14 | Video decode — software | works | The identical pure-Rust decoders (H.264, HEVC, VP9, AV1, ProRes, DNxHR, MJPEG, MPEG-2, AAC, Opus…). |
| 15 | Video decode — hardware | partial | WebCodecs `VideoDecoder` for H.264/HEVC/VP9/AV1 **in MP4/MOV**; automatic fallback to the software decoder. No hardware decode for Matroska/MXF/Ogg containers. |
| 16 | Video encode — H.264 | works | Three paths: the browser's encoder through WebCodecs (hardware when present; **opt-in per export**, Hardware encoding: Auto; single-pass 8-bit SDR MP4/MOV only), and the built-in software encoder (every setting: two-pass, High 10, HDR, MXF Annex B) single-threaded/stepped. |
| 17 | Video encode — HEVC, AV1 | cloud | Hardware-only encoders are registered natively; no software encoder exists on any target. The cloud render queue runs them on the cloud host: the format list offers H.265/AV1 as soon as the service's `encoders` reports them (`filmcraft.cloudRender.capabilities()`). |
| 18 | Video encode — ProRes / DNxHR / APV / MJPEG | works | The same software encoders as native, stepped on the UI thread. |
| 19 | Audio encode (AAC, FLAC, MP3, PCM) | works | Same encoders as native. |
| 20 | Export execution | partial | Stepped (one frame per `pump_jobs`, batch 1, no render/encode overlap) — the same output bytes, slower and cooperative. Output is a (paced) download or handed to the host. |
| 21 | Export formats | partial | Every format with a built-in encoder (H.264, ProRes, DNxHR, APV, MJPEG, MXF, image sequences, GIF, WAV/AIFF/AAC/MP3/FLAC); **not** HEVC/AV1 (see #17). |
| 22 | Background jobs (render previews, proxies, Project Manager, mask tracking, scene detect, narration) | partial | Run inline on the UI thread (`wait \|\| wasm32` → synchronous); no FIFO media queue. Proxies for scrubbing are generated in-browser (stepped `media.createProxies`). |
| 23 | Monitor frame rendering | partial | `FrameServer::pump` between frames (6/24/40 ms budgets); native uses worker threads. Scrub uses the attached 480p proxies with no effects. |
| 24 | Timeline waveforms / thumbnails | partial | Computed synchronously on the UI thread. |
| 25 | Speech recognition (transcription) | missing | The `whisper` feature is not built for wasm; `transcript.generate` errors with a clear message. **Cloud** is the natural backend for transcription. |
| 26 | TTS / narration | partial | Built-in formant voices everywhere; the neural-voice feature is native-only. Narration rendering/export works. |
| 27 | Captions | works | Pure crate: SRT/VTT/SCC/MCC/EBU STL/TTML, burn-in, export (as download). |
| 28 | Window management | partial | One canvas; floating panels are in-canvas; no native per-panel OS windows. |
| 29 | Menu bar | partial | Header hamburger popover (also the non-macOS desktop look); no native macOS menu bar on web. |
| 30 | Clipboard | partial | Text works. Media pastes work through the paste event's files (a copied screenshot or file-manager files run `edit.pasteMedia`: placed on the Timeline when it has focus, imported into the shown bin); the menu's Paste item still only sees clips copied in FilmCraft, because a browser page cannot read the clipboard without a gesture or permission. |
| 31 | Local storage (OPFS) | works | Quota-aware: `navigator.storage.persist()` at start-up, `estimate()` reported and re-checked after big media writes (`filmcraft.storage.info()`), quota errors evict the oldest cached media/proxies (never `recovery/`) on a natively-tested plan (write + 4 MiB headroom, oldest first) and retry, evictions say so on the status bar, near-full warns once. Sources too large for the quota stream instead of downloading. |
| 32 | Keyboard shortcuts | works | The same engine registry; no native macOS menu shortcut display. |
| 33 | Control channel for agents | partial | `window.filmcraft` JS API + the headless `FilmCraftBridge` (same command registry). No TCP/stdio/MCP, no exit codes. |
| 34 | Headless CLI | cloud | No path-based CLI, MCP server, or stdout JSON stream in the browser. The bridge mirrors its commands; the cloud render queue runs the real CLI on the cloud host. |
| 35 | Network / HTTP | partial | Browser `fetch` only, CORS applies. URL media import, cloud workspace, ranged streaming. |
| 36 | App update checks | missing | Native-only; the check returns nothing on web (a hosted page is updated by redeploying it). |
| 37 | Crash logs | partial | In-page failure overlay + `window.filmcraftLoad.fatal`; no crash files. |
| 38 | Color management | works | Pure math (transforms, HDR tone-map, LUTs); no OS display-profile detection (native doesn't read one either). No native color picker (FilmCraft's own picker shows). |
| 39 | Scopes | works | Waveform/parade/histogram/vectorscope; the scopes panel floats as an OS window only natively. |
| 40 | Fonts | partial | Bundled Inter, JetBrains Mono, Thai face; Noto Serif and system fonts (CJK/RTL fallbacks) are not in the web bundle; hosts can inject faces (`add_font_data`). |
| 41 | Localization | works | Full catalogs; System Language from `navigator.languages`. |
| 42 | System theme sync | partial | egui's browser report only; no host hook. |
| 43 | Open URL / reveal in file manager | partial | URLs open a new tab; no `open_path` (Edit Original, Reveal Log Files answer nothing). |
| 44 | Fullscreen | works | Browser Fullscreen API on the canvas (`fullscreenchange` keeps the state true); the header button, `Ctrl+\``, cinema mode and double-click in the player all drive it. Embeds need `allowfullscreen`. |
| 45 | Preview player | works | `?player` boots playback-only: the Program monitor and its transport fill the window, no editor chrome; `filmcraft.player` loads the project (file/URL + media) and drives play/pause/seek. The same wasm — no second download. |
| 46 | Accessibility (AccessKit) | missing | The web runner build does not enable `accesskit`. |
| 47 | Performance stats | partial | No thread/process CPU times. |

## What a cloud backend could provide

A native headless service (the CLI's engine, or `filmcraft-cloud` grown beyond its loopback PoC)
closes exactly the gaps that are *compute or OS facilities*, not *user-local hardware*:

| Gap | Remote strategy |
|---|---|
| HEVC / AV1 export (#17) | **Implemented**: `filmcraft-cloud` queues a render and runs `filmcraft-cli export` on its host; `GET /api/v1/capabilities` reports the host's encoders, and the export panel offers H.265/AV1 when the service reports them. The finished file downloads with `Range` support. |
| GPU export rendering (#13) | The same queue renders effects-heavy timelines on the server's GPU (2.4–3.2× on such timelines natively), encodes there, and returns the file. |
| Queue state | `GET /api/v1/render` polls the queue, or `GET /api/v1/render/{id}/events` streams `status` events (SSE); the browser's `filmcraft.cloudRender` wraps both, and the export panel's queue column shows cloud jobs beside local ones. |
| Transcription (#25) | `transcript.generate` against a server-side Whisper; `transcript.set` (import) already works in-browser, so only the ASR step moves. |
| Proxy / preview baking | Transcode 480p proxies server-side for projects whose sources live in cloud storage (the cloud workspace's `X-Source-ETag` proxy contract already models this). |
| Full CLI surface (#34) | The real `filmcraft-cli` (MCP, scripts, probes) behind the service. |

What no cloud backend can close: microphone capture (#11, user-local), native OS windows (#28),
clipboard file paste (#30, browser security), system fonts (#40), AccessKit (#46) — those are
browser platform limits, and the local substitutes are the answer.

## Decisions recorded

- **H.264 encode**: browser-native first (WebCodecs `VideoEncoder`, hardware when present), the
  software encoder as the universal fallback; a cloud encoder is not needed for H.264. Upstream
  `craft-video` has no wasm-threaded encoder (its `threads` feature is plain rayon; no
  SharedArrayBuffer variant, no open work), so single-threaded software encode stays the floor.
- **Cloud media**: proxies always prefetch and cache (small, reused everywhere); full-resolution
  sources prefetch while the quota plainly has room and **stream over HTTP ranges when it does
  not** (`cloudWorkspace.importAsset {mode: "auto"|"prefetch"|"stream"}`), degrading to a download
  when a server does not answer `206`.
- **Cloud rendering**: the queue lives in the cloud workspace service and runs the CLI on its
  host, one job at a time, with the project's media paths rewritten to the stored assets. The
  browser submits the project document and settings; the queue is read by polling or SSE, and
  the finished file is served with byte ranges. H.265/AV1 are offered exactly when the service's
  `encoders` says the host has them.
- **Local storage**: persist at start-up, report the quota, evict cached media (oldest first,
  never recovery data) on `QuotaExceededError`, and warn once when nearly full. Every failure
  path degrades — the app never depends on OPFS succeeding.
