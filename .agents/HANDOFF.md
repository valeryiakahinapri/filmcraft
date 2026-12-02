# FilmCraft session handoff

This note records the seam between the completed web-capability round and a fresh sandbox. It is
not the project roadmap; derive the next work from the user's latest request and the public
worklists. See [agent context](CONTEXT.md) and the
[WASM/bridge skill](skills/filmcraft-wasm-toolchain/SKILL.md) for durable context and operating
guidance.

## Published state (this round: browser-native encoding, embedding, storage)

(Rounds before this one — the v0.21.0 release, the workflow-stage redesign and the 480p proxy
workflow that fixed the sluggish scrub — are pushed on `origin/main` and documented in their own
commits' records; their behaviour is described by `docs/web.md`.)

Everything below is on the branch, gated in a real browser, and deployed to the preview
(build `1af672626cdf4e62`, rebased onto the proxy-workflow `origin/main`; wasm 53,900,927 B,
`.wasm.br` 12,062,302 B — the larger bundle carries the proxy round too).

1. **WebCodecs H.264 encoding** (`apps/filmcraft-web/src/webcodecs_encode.rs`): the browser's
   `VideoEncoder` — hardware when the platform has one — behind the engine's `VideoEncoder`
   trait, opt-in per export (**Hardware encoding: Auto**, exactly like VideoToolbox/NVENC on the
   desktop; the software encoder stays the universal fallback and runs everything the browser
   encoder declines: two-pass, High 10, HDR, MXF). The async bridge is the existing
   `filmcraft_media::pending` protocol: `encode` returns the packets of *earlier* frames (the
   software encoder works the same way with B-frame reordering), `flush` pending-marks while
   frames are in flight, the `avcC` for the MP4 track comes from the first output chunk's
   `decoderConfig.description`, and stall/error guards fail the export loudly instead of writing
   a broken file. `export/src/job.rs` keeps the flush tail across a pending step. The headless
   `FilmCraftBridge` registers the browser encoder (CLI symmetry: the CLI registers the OS
   encoders) — under Node the probe is empty, so the js-bridge oracle still exercises the
   software encoder.
   **Browser gate**: probe `["baseline","main","high"]`; a 48-frame 960×540 export ran
   `encoder=WebCodecs` in **1010 ms vs 2888 ms software (2.9×)** — and that is Chrome's own
   *software* H.264 in this GPU-less container; real hardware is faster still. The exported file
   ffprobes as H.264 High 4:2:0 Bt709-limited 24 fps with AAC, decodes clean in ffmpeg, and is
   **99.96 % pixel-identical** to the source frames. Two real bugs were found and fixed by this
   gate: a `u64::MAX` "nothing submitted yet" sentinel that made the dedup guard skip *every*
   frame (export "succeeded" with no video track), and i64→BigInt timestamps the `VideoFrame`
   constructor rejects (they cross as f64 now).
2. **The Import stage is hidden in the web build** (`ui.show_import_stage`, default off on web,
   a `ui.set {showImportStage}` flag everywhere else): the entry point is gone but the screen,
   `mode:"import"` and its code are all intact; an Import mode entered while hidden shows the
   workspace instead, so nothing strands the user. Covered by `embedding_ui` kittests.
3. **Dark-mode dock-card borders** (the "crammed" complaint): new `Tokens::card_border` — the
   dark themes outline a card in the *gap's own colour* (black/`rgb(20)`), so the rounded
   corner reads as breathing room, exactly like Light always did; in-panel separators keep
   their `0x30` line, Accessible Colour Contrast lifts the card edge to `0x50` on purpose.
   Theme test pins all of this.
4. **Browser-level fullscreen**: `HostHooks::set_fullscreen`/`fullscreen` + `fullscreen.rs` wire
   the header button, `Ctrl+\`` and cinema mode to the Fullscreen API on the canvas (eframe's
   web backend drops `ViewportCommand::Fullscreen`), with `fullscreenchange` keeping the state
   true however it changes. Native builds send the viewport command as before; the desktop app
   needed no change.
5. **The preview player** (`?player`): the same wasm, booted into playback-only — the Program
   monitor and its transport fill the window on black, no header/dock/dialogs/status bar, no
   demo project or recovery snapshot, no auto-save, double-click the picture for fullscreen.
   `filmcraft.player.load(project, {media, autoplay})` imports the media, opens the project and
   optionally rolls; `play/pause/toggle/seek/state` drive the same control channel as any page.
   Covered by `embedding_ui` kittests (mode shape + transport) and the gate (namespace live).
6. **Storage robustness**: `navigator.storage.persist()` at start-up, `estimate()` reported
   (`filmcraft.storage.info()`, `filmcraft.info().storage`), a once-per-session near-full
   warning, and every OPFS write path retrying once after evicting the *oldest cached media and
   proxies* (never `recovery/`, the unsaved work) on `QuotaExceededError`; `filmcraft.storage
   .evict()` is the manual hatch. Cloud sources pick their own strategy
   (`cloudWorkspace.importAsset {mode:"auto"|"prefetch"|"stream"}`): prefetch while the quota
   plainly has room, **stream over HTTP `Range`** when it does not — `fs::register_url` serves
   URL entries from the existing 1 MiB chunk cache through ranged GETs (a server that does not
   answer 206 falls back to the download, and the reply says which path ran via `streamed`).
7. **The exhaustive native↔web gap list** is now `docs/web-parity.md` (47 capability rows + the
   cloud-backend table: what a native headless service could close — HEVC/AV1 export, GPU
   render, transcription, proxy baking, the full CLI — and what no cloud can close:
   microphone, OS windows, clipboard paste, system fonts, AccessKit). `docs/web.md` gained the
   Encoding / preview-player / storage sections and its stale thread claims are corrected;
   `gaps.md` G20 is re-scoped to what actually remains.

Upstream `craft-video` has no wasm-threaded encoder (its `threads` feature is plain rayon; no
SharedArrayBuffer variant, no open work), so browser-native encode is the answer to the wasm
H.264 question and no cloud encoder is needed for H.264.

## Quality gates that ran on this branch

In this sandbox (rustc 1.95.0, restored by `scripts/toolchain-restore.sh`; binaryen 133 in
`~/my-project/tools`): fmt clean; `cargo check` + clippy clean on both targets for every
touched crate (the only warnings left are pre-existing in untouched code); the full
`filmcraft-export` suite **163 passed** (including the new flush-pending regression test);
`filmcraft-ui-egui` theme tests **14 passed** and the `embedding_ui`/`cinema_ui`/`workspaces_ui`
kittests **16 passed**; wasm release built, wasm-opt'd, Brotli'd (round-trip verified) and
deployed to the preview; the browser gate above ran against the deployed build
(`scripts/browser-gate.sh` + `scripts/gate-js/gate.js`, results in the session transcript).

### Sandbox workarounds this round

- The sandbox now **reaps every background process at the end of each tool call** (server,
  Chrome daemon, even `setsid`+`nohup`+disown). Anything long-running must live entirely inside
  one Bash invocation: `scripts/browser-gate.sh` starts the dev server, drives agent-browser and
  tears both down within a single call. The next dev-server start is
  `node_modules/.bin/next dev -p 3000` from `/home/z/my-project` (bare `next` is not on PATH).
- agent-browser returns JSON-quoted strings: strip the quotes (`tr -d '"'`) before comparing
  eval results in shell, or polls spin to their timeout.
- `/filmcraft` (no trailing slash) serves `index.html` with the document at the root, which
  breaks the page's relative `./filmcraft_web.js` import — link the page as
  `/filmcraft/index.html`.
- Build memory/disk as before: `-j2`, `CARGO_INCREMENTAL=0`, codegen-units 16, kill the server
  and Chrome before `wasm-bindgen`/`wasm-opt`; `target/release` and the wasm tree alternate
  (delete one before building the other when the disk is tight).

## Immediate seam for the next session

1. The 16 pre-existing `filmcraft-ui-egui` kittest failures on `main` (documented above the
   seam in the previous round's record; they pre-date this fork's work) are still the red on
   CI — the upstream rebase remains the first thing to try.
2. Natural follow-ups to this round: an AccessKit web build (`accesskit` feature for the web
   runner), microphone capture for voice-over (`getUserMedia`), clipboard-media paste, and the
   cloud backend growing real proxy baking (the `X-Source-ETag` contract already models it).
   `docs/web-parity.md` is the worklist.
3. The gate clip (`ffmpeg testsrc2`, 960×540@24, 2 s) is regenerated by
   `scripts/browser-gate.sh`'s sibling step (`/tmp/gate/gate.mp4`) — regenerate rather than
   committing it.
