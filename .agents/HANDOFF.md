# FilmCraft session handoff

This note records the seam between the completed web-capability round and a fresh sandbox. It is
not the project roadmap; derive the next work from the user's latest request and the public
worklists. See [agent context](CONTEXT.md) and the
[WASM/bridge skill](skills/filmcraft-wasm-toolchain/SKILL.md) for durable context and operating
guidance.

## This round: clipboard media paste, a tested storage plan, the menu that fits the window

Everything below is on `main`, compiled for wasm32, and gated in a real browser
(`scripts/gate-round.sh`, headless Chrome with `--webgpu`). Build hash `1d4f4c6b34375b6b`,
wasm 53,714,132 B (sha256 `3a9dd8e1…`), `.wasm.br` 12,104,710 B, deployed to `public/filmcraft`.

1. **Clipboard media paste — parity gap #30 closed** (`apps/filmcraft-web/src/clipboard.rs`):
   eframe's web backend hands a paste event's *text* to egui and drops its files, so a screenshot
   copied in another app pasted as nothing. The web crate now owns paste events that carry files
   (a capture-phase window listener, so it runs before eframe's own; `prevent_default` +
   `stop_propagation` keep the browser from also inserting the file's text form): the files are
   registered as blob-backed virtual files and prewarmed exactly like drops, keep their recovery
   copy, then `edit.pasteMedia` runs on the UI thread — placed on the Timeline at the playhead
   when it has the focus (Shift+Ctrl+V inserts; the keydown reads the modifier the paste event
   itself does not carry), imported into the shown bin otherwise — through the same pending-retry
   loop the drop path uses, because a Blob's first read answers "still loading". A single-file
   paste attaches the same automatic 480p proxy a drop gets. Text-only pastes still go to
   eframe. The menu's Paste item still only sees clips copied *in FilmCraft* — a page cannot
   read the clipboard without a gesture or permission; `web-parity.md` row 30 says so.
   **Gate**: with the Timeline focused, a synthetic paste of a PNG placed and selected a fresh
   clip (`placed and selected clip 900026`).
2. **Storage is a tested plan, and it talks** (`storage.rs`, new `storage_rules.rs`): the
   eviction policy is a pure module — oldest first, the write's size plus 4 MiB of headroom,
   deterministic ties — with 7 native tests (`tests/it/storage_rules.rs`; the web crate's
   it-suite: 27 passed). `make_room` uses it, and an eviction that removed something now says so
   on the status bar, because a reloaded project must re-import (or re-fetch from the cloud)
   what it dropped. The near-full (90 %) warning re-checks after big media writes too — a kept
   import copy (`recovery.rs`), a prefetched cloud source or a cached cloud proxy (`cloud.rs`)
   — not only at start-up.
3. **The never-run ui-egui suite ran — 416 passed, and it caught a real regression** (`dock.rs`):
   the foldable bin column's `Node::Dock` made the legacy workspace writer return `None`
   (`legacy::write` had no arm for it), silently degrading every default-workspace save for
   pre-dock readers. Fixed: a dock's columns serialize into the old tree form — nested
   horizontal splits in left-to-right order (an End dock's edge column is the outermost second
   child, exactly where it sits), each column's groups stacked vertically with their preferred
   heights as fixed first shares; the folded/iconic state has no old form, so its groups still
   appear, as tabs. Compat tests pin the mapping. The suite (first run in any session — disk had
   never allowed it) is otherwise green: 416/416 in this sandbox, theme seam and dock folds
   included.
4. **The panel ≡ menu fits the window** (`panels.rs`): the width cap (320 pt, from `18463fb5`)
   moved out of the ScrollArea to bound the popup Area itself, and the popup's x is clamped so a
   ≡ button near the right edge slides its menu left to fit, the way egui's own popups flip.
   **Gate**: the bin column widened to 560 pt, the Project ≡ menu measured `[955, 87, 320, 390]`
   of a 1280-viewport — fits. (The full-width blowout itself was verified fixed first: every
   panel menu ≤ 320, the header hamburger 240, in a live probe of the deployed build.)
5. **Hongguo presets re-verified** against the platform's published upload guidance (MP4/H.264,
   1080×1920 9:16, 25–30 fps, 8–12 Mbps with a 4 Mbps floor, AAC-LC 48 kHz 128–192 kbps
   stereo, Rec.709, no watermarks or black bars): the presets from `18463fb5` are correct;
   no change needed.

### Checks and the sandbox this round

- `cargo test -p filmcraft-web`: 27 passed (re-verified after the round's changes).
  `cargo test -p filmcraft-ui-egui`: 416 passed. `cargo fmt --check` and clippy clean on both
  touched crates (run before the build; nothing Rust changed after).
- The browser gate ran twice against the deployed build: the first run surfaced that the paste
  check's assertion was wrong (pasteMedia *replaces* the selection, so a placed clip can shrink
  the count — assert a fresh selection id, not growth); the second run is fully green, including
  this round's two new checks (menu clamp, paste) and the prior round's cloud queue, fold,
  layout, exports and storage checks. Visual screenshots remain unavailable in this GPU-less
  container (headless Chrome never presents a WebGPU canvas); a human pass on a GPU machine
  should still look at the dark theme's panel gap and the export panel's queue column.
- **Never delete `target/release` (or `target/debug`) while a staged wasm build is in flight**:
  the wasm target's rustc also links against the *host* profile dirs (`-L dependency=target/
  release/deps`) for build scripts and proc macros, so wiping them changes the metadata hash of
  nearly every crate and the next stage recompiles the whole chain from scratch (found the hard
  way: one `rm -rf target/release` cost a full recompile). Staged builds run back-to-back with
  nothing deleted in between resume cleanly.
- The release build ran with a temporary per-package `codegen-units = 8` block in `Cargo.toml`
  (this sandbox's 4 GB host OOM-kills the single-CGU compiles; ThinLTO re-merges them, so the
  shipped code barely differs). The block was reverted after the build, as marked; the committed
  `Cargo.toml` is the clean one.

## Previous round: the cloud render queue, the foldable bin column, the dark seam

(Everything below is pushed as `18463fb5`; rounds before it — browser-native encoding, embedding,
storage that survives its quota — are pushed on `origin/main` and documented in their own
commits' records; their behaviour is described by `docs/web.md`.)

1. **Cloud rendering** (`apps/filmcraft-cloud/src/render.rs`, `apps/filmcraft-web/src/
   cloud_render.rs`): the cloud workspace service queues renders and runs `filmcraft-cli` on its
   host, one job at a time. `POST /api/v1/render {project, settings, name, media}` rewrites every
   media path the browser named to the stored asset file, writes the job's project and settings,
   and spawns the CLI export; the job's state is served by the list, per-job `GET`, an SSE
   stream, and a `Range`/`ETag` file download; cancel/remove included; a job interrupted by a
   restart is marked failed at the next start. `GET /api/v1/capabilities` asks the CLI once
   which encoders the host has. The browser side is `filmcraft.cloudRender` and a
   `HostHooks::cloud_render` the export panel uses: **Cloud rendering** sends *Send to Queue* to
   the cloud, the queue column lists cloud jobs with Download/Remove, and the format list offers
   H.265/AV1 exactly when the service's `encoders` says the host has them.
2. **The bin column folds** (`dock.rs`, `dock_ui.rs`): the Editing workspace's bin column is an
   End **dock column**, so it collapses to a rail of icons and the chevron expands it again; a
   drag past `FOLD_WIDTH` (180 pt) folds it. The top-left group shows **Source** first.
3. **The dark seam**: craft-ui's `LineBorder` is pinned to the app background in the dark
   themes, so the frame line and the drag seam vanish into the gap; Light keeps its tone.
4. **Hardware encoding is the default** (`HardwareEncoding::Auto`), the software encoder the
   fallback everywhere. 175 export tests pass with the new default.
5. **Hongguo short-drama presets**: `Hongguo Short Drama 1080×1920` (H.264 High, 30 fps, 10 Mbps
   VBR, 2 s keyframes, AAC-LC 48 kHz 192 kbps, Rec.709, scaled to fill) and `… 720×1280`
   (6 Mbps, 128 kbps).

Upstream `craft-video` has no wasm-threaded encoder (its `threads` feature is plain rayon; no
SharedArrayBuffer variant, no open work), so browser-native encode is the answer to the wasm
H.264 question and no cloud encoder is needed for H.264.

## Quality gates that ran on this branch

In this sandbox (rustc 1.95.0, restored by `scripts/toolchain-restore.sh`; binaryen 133 in
`~/my-project/tools`, symlinked into `~/.local/bin` for the release pipeline): fmt clean;
clippy clean on the touched crates and targets; the web crate's it-suite **27 passed**;
`filmcraft-ui-egui` **416 passed**; wasm release built (staged through the 10-minute tool-call
cap), wasm-opt'd, Brotli'd (round-trip verified) and deployed to the preview; the browser gate
above ran green against the deployed build (`scripts/gate-round.sh` +
`scripts/gate-js/gate.js`, results in the session transcript).

### Sandbox workarounds this round

- The sandbox **reaps every background process at the end of each tool call** (a `setsid nohup`
  release build died between calls mid-compile). Anything long-running must live entirely inside
  one Bash invocation, or run in stages: `timeout 570 cargo build …` per call resumes from the
  persisted artifacts — provided no host artifact tree was deleted in between (see the warning
  above).
- agent-browser returns JSON-quoted strings: strip the quotes (`tr -d '"'`) before comparing
  eval results in shell, or polls spin to their timeout.
- Link the page as `/filmcraft/index.html` (the no-slash form serves the document at the root
  and breaks the relative `./filmcraft_web.js` import).
- Build memory/disk as before: `-j2`, `CARGO_INCREMENTAL=0`, `CARGO_PROFILE_RELEASE_
  CODEGEN_UNITS=16` in the environment, kill the server and Chrome before `wasm-bindgen`/
  `wasm-opt`; the gate's cloud service needs `filmcraft/target/debug/filmcraft-cloud`, which the
  release pipeline's cleanups tend to wipe — rebuild it before gating.

## Immediate seam for the next session

1. Natural follow-ups: an AccessKit web build (`accesskit` feature for the web runner),
   microphone capture for voice-over (`getUserMedia`), and the cloud backend growing real proxy
   baking (the `X-Source-ETag` contract already models it). `docs/web-parity.md` is the
   worklist.
2. The gate clip (`ffmpeg testsrc2`, 960×540@24, 2 s) lives at `/tmp/gate/gate.mp4` and is
   copied to `public/gate.mp4` by the gate script — regenerate rather than committing it.
3. A human GPU pass should look at the dark theme's panel gap, the export panel's queue column,
   and now the folded bin rail.
