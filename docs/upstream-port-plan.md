# Upstream survey and port plan (`storytold/filmcraft`)

*Survey date: 2026-12-24. Upstream `main` at `5a1dcee991cd920338c7fa9eb81d4581a9d2da61`
(2026-12-22). Our fork's merge base with upstream is `73031274` (2026-11-25); upstream is
**4,072 commits** past it, **3,925** past the `v0.21.1` tag, with **1,323 merge commits** and
**513 merged pull requests** in the 7–23 December window. Method: a bare clone of upstream `main`
plus the GitHub compare/commits/search APIs; counts are exact from `git rev-list`.*

## 1. Shape of the change

| Area | Share of changed files | What it means for us |
|---|---|---|
| `crates/ui-egui/src/panels` | 9.0% | The biggest churn; the panel set is being reworked |
| `crates/ui-egui/tests/it` | 11.9% | The integration suite grew with the panels |
| `crates/engine/src` | 11.4% (+34,366/−3,042 lines) | Commands, transcripts, proxies, shortcuts, script |
| `crates/export/src` | 2.5% | Encoders, queue, captions |
| `crates/platform/src` | 1.4% | VAAPI AV1/VP9, QSV, NVENC, Media Foundation |
| `crates/format/src/project_folder` | 0.8% | The experimental `.fcmod` project folder |
| `apps/filmcraft-web` | 24 files, +1,108/−675 | Web fixes and the font pipeline — see §3.3 |
| `apps/filmcraft-cloud` | **0 files** | Upstream has no cloud service; it is ours alone |

Commit-subject buckets (overlapping, 4,072 commits): UI 827, project/media 489, infra/CI 417,
engine 320, export/render 289, codec 151, perf 103, cloud/storage 80, web/wasm 61. The "cloud"
bucket is almost entirely proxy/cache/storage work, not a service.

## 2. The major changes, by theme

### 2.1 Project data — the biggest seam for a SaaS fork

- **Schema v22** (`docs/project-files.md`): v20 mask colour ranges, v21 MXF component identities
  and paths, v22 discrete 7.1 audio (`Surround71`). Our build writes v19 and refuses anything newer.
  Upstream documents the release matrix: 0.21.0 writes v19; the next release writes v22.
- **Experimental project folders (`.fcmod`)**: one JSON record per bin/item/sequence, content-addressed
  filenames (lowercase SHA-256 of contents), a `project.fcmod` manifest mapping stable ids to files,
  an envelope/view/inventory record, incremental crash-recovery checkpoints, auto-save versions in
  `Auto-Save/`, an `--experimental-project-folders` flag, and a native `project_folder` example that
  packs/unpacks/inspects/rescues. This is the same design a cloud workspace needs: per-record
  writes, content addressing, cheap diffs, partial recovery. **Size:** ~2,900 lines across ten
  files in `crates/format/src/project_folder/` (`editor.rs` 835, `retention.rs` 561,
  `recovery.rs` 335, `checkpoint.rs` 269, `revisions.rs` 235, `mod.rs` 234, plus four small
  modules) and three integration test files (`folder_retention`, `folder_session`,
  `project_folder`).
- **Project import**: `file.import {paths: ["source.fcproj"], bin?}` brings another project's bins,
  items and sequences into the current one, referencing media in place and listing missing media.
  One undo step. The CLI form is `filmcraft-cli --project destination.fcproj --save import source.fcproj`.
- **Save safety**: the first save over an older project keeps a backup; auto-save rotation keeps the
  file just written; a New Project window names and saves before editing; unsaved changes are
  snapshotted before New/Open/Demo/Import replaces the project.
- **Newer-file handling**: a build refuses a project written in a newer schema rather than opening
  it partially and dropping data. Our hosted build will meet this daily until we adopt v22.

### 2.2 Control protocol and automation

- **Authentication handshake**: the first frame must be an `auth` request with the token
  (`FILMCRAFT_CONTROL_TOKEN` or `FILMCRAFT_CONTROL_TOKEN_FILE`); the old top-level `token` field is
  rejected with `authentication required`. The documented port moved from 9876 to **9886** to avoid
  Blender's MCP add-ons. Transport moved to `craft_automation::server`.
- **`ui.inspect`** now reports `frameNumber` / `passNumber` (did the window draw since my action?)
  and a `control` block (`{port, listening, error}`).
- **`ui.elements`** returns `widgetId`, `value` and `label` for every interactive element, so a
  client can click by accessible name or stable widget id.
- **New methods**: `ui.pick` (answer the next file picker), `ui.fileDrag` / `ui.drop` /
  `ui.release` (file drag phases), `ui.debug.job` (stand-in job cards), `ui.dialog.set`,
  `ui.set {cpuPreview}`, `ui.set {projectTranscriptQuery}`, `gfxEdit`, `transcriptExport`.
- **`perf.stats`** gained GPU counters (`planeUploads`, `reusedUploads`, `readbacks`), hardware
  decode fallback reasons, and the monitor's `shownScale` / `shownDraft`.
- **`ui.drag {hold: true}`** leaves the pointer down mid-drag; `ui.click {fx, fy}` targets a
  fraction of an element's rect.

Implication: our browser gate and any host that speaks the control protocol must send `auth`
first. The richer `ui.elements` also makes a typed browser SDK much more feasible (see the gap
analysis, G8).

### 2.3 Web build

Upstream changed 24 files (+1,108/−675) in `apps/filmcraft-web`:

- **WebGL2 fallback**: eframe's `wgpu` feature is enabled (we deliberately disabled it for size);
  `?webgl` forces WebGL2, `?cpu` forces the CPU compositor, and `index.html` reloads with WebGL2
  when WebGPU is present but fails to start (the retry logic is at `index.html:83-85` in the
  0.21.1 web bundle). This is the single most valuable web port for us.
  **Measured cost**: upstream's 0.21.1 web bundle is a **69,985,540-byte WASM** (gzip 23.4 MB)
  against our **53,914,820-byte** build (Brotli 12.2 MB). Most of the difference is bundled fonts
  (the zip carries OFL notices for CJK, Devanagari, Georgian, Hebrew, Arabic, Nanum Gothic,
  Biz UD and Shippori faces), not the glow backend — so a glow-only port should be measured on
  its own before assuming the full +16 MB.
- **On-demand fonts**: `fonts.rs` fetches craft-fonts interface faces from `fonts/ui/` with
  SHA-256 Subresource Integrity; the Simplified Chinese face is a separate asset
  (`filmcraft-cjk-sc.otf`) fetched when Chinese is chosen; Indic and script fallbacks are served
  the same way. `tests/smoke.mjs --language-fonts` covers the failure/retry flow.
- **BrowserFiles**: picks and drops are handled by reference and downloads are paced; the old
  `download_pacing.rs` and `recovery_policy.rs` modules were removed in favour of the shared
  implementation.
- **Recovery**: the first unsaved changes are written at once; only the file that answers a Locate
  pick relinks.
- **Diagnostics**: `diag.rs` reports browser/diagnostic state; `names.rs` centralises file naming;
  errors that were silently dropped are now logged.
- **Import**: a DNx/ProRes MP4 whose first frame is still being fetched fails to open and is
  retried; import-bin tests cover the paths.

### 2.4 Engine, effects and export

- **Speech-to-text** moved to `craft-asr` (Whisper) with a model download dialog, background
  transcription with progress and cancel, per-channel/range transcription, and transcript search
  across all project sources.
- **Lined Script**: a screenplay panel with rows, takes, marks and independent thumbnails
  (`docs/lined-script.md`, schema v19 Script items).
- **Interchange**: Premiere `.prproj` import (G2), OTIO/FCP7 XML timing fixes, AAF hostile-storage
  tests moved to craft-aaf, EDL over reversed clips.
- **Effects**: a large parity pass on transition and effect defaults (wipes, blurs, glitch, light
  leaks, mosaic, lens flare, VHS damage), plus new GPU wipes.
- **Export**: Matroska (MKV), uncompressed QuickTime (2vuy/v210/24-bit RGB), caption sidecar
  reporting, export-frame parent folders, default output folder, queued clips from a bin.
- **Codecs**: H.264 High 4:2:2 / High 10 decode, HEVC 4:2:2 10-bit software decode, AVIF stills,
  OpenEXR via craft-exr, ProRes colour tags, Matroska WebM alpha via the shared reader.
- **Hardware**: Intel QSV encode on Windows, VAAPI VP9/AV1/VP8 decode, NVDEC VP8, Media Foundation
  VP8 decode, NVENC H.265 on Linux, AMF/QSV sessions.
- **Timeline/UI**: Home page, track-height resize with Shift+wheel, source-level waveforms,
  transition hit-testing, keyframe zoom, Paste Attributes by category, shortcut presets, project
  panel sorting/search, a Tools panel that wraps, a New Project window, a trash can on the Demo card.

### 2.5 Infrastructure

- Craft-libs is pinned repeatedly (`69c746e9`, `f9bc79a98`, `5de399617`, `9ed0b22`, `96d8442`);
  the UI, formats, codecs and colour transforms increasingly come from shared crates.
- CI split macOS Intel/Apple-silicon builds, added `full-ci` for macOS-only crates, cache-prune
  workflows, and a nightly signer that admits Intel macOS.
- Packaging: `filmcraft-cli` inside `FilmCraft.app`, Homebrew install docs, Flatpak reading the
  shared Craft font store, nightly tar launcher fixes.

## 3. What this means for the fork

### 3.1 Divergence map

Our fork-only code sits in three places:

1. **`apps/filmcraft-cloud`** — untouched upstream, no conflict ever.
2. **`apps/filmcraft-web` additions** — `cloud.rs`, `cloud_render.rs`, `cloud_rules.rs`,
   `storage.rs`, `storage_rules.rs`, `fullscreen.rs`, `hostmode.rs`, parts of `api.rs`, `lib.rs`,
   `fs.rs`, `host.rs`, `import.rs`, `recovery.rs`, `opfs.rs`. Upstream touched 24 files in this
   crate, including `api.rs`, `fs.rs`, `host.rs`, `hostmode.rs`, `import.rs`, `lib.rs`, `opfs.rs`,
   `recovery.rs` — the exact files our cloud/host work lives in. **This is the conflict hotspot.**
3. **Engine/UI patches** — the layout, scrub-ladder, header and dock work in `crates/ui-egui` and
   `crates/engine`. Upstream's panel churn (9% of files) will conflict with our dock/header edits.

### 3.2 Strategy — three lanes and a prerequisite

**Lane 0 (prerequisite): drive the conflict surface to zero.** Measure it as *the number of
upstream files the fork edits*. Today our cloud/host code lives inside upstream-owned files
(`api.rs`, `fs.rs`, `host.rs`, `hostmode.rs`, `import.rs`, `lib.rs`, `opfs.rs`, `recovery.rs`),
which is exactly where the next tag's diff lands. Move `cloud*`, `storage*`, `hostmode` and
`fullscreen` into a crate or module that consumes `filmcraft-web` through the existing
`post`/`set_context` hooks, so a checkpoint becomes "apply the diff, re-add our new files".
Without this, every checkpoint pays the same conflict bill again.

**Lane A: content checkpoints, not history rebases — with an abort criterion.** Upstream rewrites
history; a `git rebase` of 4,072 commits is not a plan, it is a data-loss event. The method used for
v0.21.1 — take a release tag's *content* as a diff (`git diff vPREV vNEW | git apply --3way`) —
applied with zero conflicts, but that was an 11-file hotfix, not evidence for a 4,000-commit tag.
Treat the next checkpoint as an experiment with a stop condition: if conflict resolution exceeds
two working days, hard-reset the branch to the tag and maintain a **patch queue** of our changes
instead of a merge. Record the outcome in §5 so the strategy is evidence-based after one round.

Two dependencies the diff will drag along, whether we want them or not:

- **craft-libs pins.** 32 crates are pinned to `a4db7995` and `craft-fcproj-format` — the owner of
  `SCHEMA_VERSION` and the migrations — to a different rev, `33fb95c7`. A tag's diff rewrites these
  pins wholesale, and schema v22 arrives *through* `craft-fcproj-format`, not as a filmcraft patch.
  Add a pin-bump gate to every checkpoint: review the craft-libs delta separately, and never bump
  `craft-fcproj-format` without running the project-file tests.
- **Cherry-picked SHAs.** Lane B commits will arrive again inside the next tag's diff and
  double-apply. Record every cherry-picked upstream SHA in §5 and exclude those patch-ids at apply
time (`git apply --3way --exclude` is not enough; filter the diff or revert the duplicates first).

**Lane B: cherry-pick high-value fixes between releases.** The upstream commits that matter most
to us are small and self-contained. Candidates, in order (record each SHA in §5 when taken):

| Change | Upstream reference | Why us | Risk |
|---|---|---|---|
| WebGL2 fallback + `?webgl`/`?cpu` | `apps/filmcraft-web` (eframe `wgpu` feature) | Reach: our build is WebGPU-only | Medium — bundle size, retest all GPU paths |
| CJK/Indic fonts on demand | `apps/filmcraft-web/src/fonts.rs`, `tests/smoke.mjs --language-fonts` | First-load bytes; we embed fonts | Medium — hosting must serve `fonts/ui/` |
| Web recovery: first unsaved change at once | PR #5722 | Data safety | Low |
| Web: only the answering Locate pick relinks | PR #5723 | Correctness | Low |
| Web: DNx/ProRes MP4 retry while fetching | PR #6173 | Import robustness | Low |
| Web: clear wasm32-only warnings | PR #6174 | Hygiene | Low |
| `ui.elements` widgetId/value/label | control protocol | Typed SDK foundation | Medium — control surface |
| `ui.pick` / file-drag phases | control protocol | Test harness and hosts | Medium |
| Control auth handshake | control protocol | Required for any control client | Medium — our gate must send `auth` |
| `perf.stats` GPU counters | control protocol | SaaS observability | Low |
| H.264 High 4:2:2 / HEVC 4:2:2 decode | codecs | Browser media reach | Medium |
| MKV export | export | Format parity | Low |
| Project import (`file.import`) | engine | Template/reuse workflows | Medium |
| `.fcmod` project folder | `crates/format/src/project_folder` | Cloud workspace primitive | High — large, experimental; treat as interchange, not a dependency |

**Lane C: converge the web/cloud design with upstream where it is heading.** The `.fcmod`
project folder is the most important strategic signal in the survey: upstream is independently
arriving at the record-per-item, content-addressed layout a cloud workspace needs. Our cloud
package format should be "`.fcmod` folder + media", and our project record should store the
manifest, not a blob. Building that now avoids inventing a second format and makes the eventual
checkpoint merge cheaper.

### 3.3 What NOT to port yet

- **Schema v22 as a standalone patch.** It belongs to a checkpoint: the migration code, the tests
  and the docs move together. Porting only the constant would produce files upstream builds refuse.
- **The Home page / Lined Script / Whisper UI.** Large feature surfaces with their own tests; they
  arrive naturally at the next checkpoint and are not on the SaaS critical path.
- **The craft-libs pins.** Our fork pins its own; moving them is a coordinated upgrade, not a
  cherry-pick.
- **The new control-protocol auth on the desktop listener.** We do not ship the desktop control
  server; only the page API matters, and it needs its own origin/auth policy (gap G9).

## 4. Rebase runbook (per release tag)

1. **Freeze and branch.** `git fetch upstream --tags`; `git switch -c checkpoint/vX.Y.Z main`.
2. **Measure the delta.** `git diff --stat vX.(Y-1).Z..vX.Y.Z` and `git diff --dirstat` to size the
   conflict surface; record the numbers in the PR description.
3. **Apply content, not history.** `git diff vPREV..vNEW | git apply --3way`; expect conflicts in
   `apps/filmcraft-web/src/{api,fs,host,hostmode,import,lib,opfs,recovery}.rs`,
   `crates/ui-egui/src/panels/*`, and `crates/engine/src/*` where our patches sit.
4. **Resolve in favor of behavior, not text.** For each conflict, read both sides' intent; our
   cloud/host additions are additive and usually re-apply cleanly on top of upstream's refactor.
5. **Run the gates.** `cargo check --target wasm32-unknown-unknown -p filmcraft-web`;
   `cargo test -p filmcraft-web`; `cargo test -p filmcraft-ui-egui --test it` (the 876-test suite);
   `cargo test -p filmcraft-engine --lib file_tests`; the browser gate against a rebuilt bundle.
6. **Rebuild and redeploy.** `packaging/web/deploy-preview.sh`; record the new build hash in
   HANDOFF and the release notes.
7. **Write the checkpoint note.** What was taken, what was left, what diverged and why — in this
   document's §5, so the next round starts from evidence.

## 5. Checkpoint log

| Tag | Date | Taken as | Conflicts | Notes |
|---|---|---|---|---|
| v0.21.0 | 2026-11 | merge | — | Base of the current fork line |
| v0.21.1 | 2026-12-07 | content diff | 0 | Media paths relative to the project (#5568) |
| next | — | content diff | expected in web/cloud + panels | Adopt schema v22, `.fcmod` design, WebGL2 |

### 5.1 Next checkpoint: task list and estimates

C0 comes first and is not optional: without it the checkpoint pays the full conflict bill again.

Estimates are agent working days on this 4 GiB / 2 CPU sandbox (the wasm rebuild alone is ~1 h;
the it-suite ~20 min per run). Order matters: each task's output is the next one's input.

| # | Task | Estimate | Done when |
|---|---|---|---|
| C0 | Modularity: move `cloud*`, `storage*`, `hostmode`, `fullscreen` out of upstream-owned web files into new modules behind the existing hooks | 2–3 d | `git diff --name-only vPREV..vNEW` intersects our edits in zero upstream files |
| C1 | Baseline: tag the current fork tip, record the deployed build hash, run it/web/engine suites and the browser gate; save the logs | 0.5 d | A baseline report exists in the round notes |
| C2 | Fetch the new tag into the bare upstream clone; compute `--stat`/`--dirstat`; list the files that overlap our cloud/host modules | 0.5 d | The conflict forecast names files, not areas |
| C3 | Branch `checkpoint/vX.Y.Z`; apply `git diff vPREV..vNEW \| git apply --3way` | 0.5 d | The tree applies or the conflicts are enumerated |
| C4 | Resolve `apps/filmcraft-web` conflicts, keeping `cloud*`, `storage*`, `fullscreen`, `hostmode` intact; prefer moving our additions into new modules over editing upstream files | 2–3 d | `cargo check --target wasm32-unknown-unknown -p filmcraft-web` is clean |
| C5 | Resolve `crates/ui-egui` panel/dock/header conflicts and `crates/engine` patch conflicts | 2–4 d | `cargo test -p filmcraft-ui-egui --lib` passes |
| C6 | Adopt schema v22 and the `project_folder` design; if the full folder editor is too large, adopt the schema and add a read-only v22 opener with a clear error. Review the `craft-fcproj-format` pin bump separately | 2–3 d | A v22 project opens or is refused with a precise message; file tests pass |
| C7 | Port WebGL2/`?webgl`/`?cpu` and the on-demand font pipeline if they are not already in the diff | 1–2 d | The editor starts with WebGPU disabled; fonts load on language switch |
| C8 | Update the browser gate and any control-protocol client to send the `auth` frame first | 0.5 d | The gate is green against the new bundle |
| C9 | Rebuild (release, `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`), wasm-opt, Brotli; measure; deploy the preview | 1 d | New hash recorded; Brotli size within 10% of 12.2 MB or a documented reason |
| C10 | Run every gate: it-suite, web tests, engine file tests, browser gate on Chrome/Firefox/Safari | 1–2 d | All green, or failures triaged as test debt vs regression |
| C11 | Docs: `web.md`, `project-files.md`, `control-protocol.md`, PLAN/HANDOFF, checkpoint log | 0.5 d | The checkpoint log row is filled |

Total: roughly 14–21 agent days including C0, dominated by C0, C4–C6. Do not start C3 without
C0–C2; a checkpoint without a baseline cannot tell a regression from pre-existing rot, and a
checkpoint without C0 pays the same conflicts twice.

**Abort criterion:** if C4–C6 exceed two working days of conflict resolution, stop, hard-reset the
branch to the tag, and switch to a patch queue (Lane A fallback). Write down which files forced the
abort.

## 6. Risks

- **Conflict burn.** Each checkpoint touches the files our cloud work lives in. Mitigation: keep
  our additions in new modules (`cloud*.rs`, `storage*.rs`) and minimize edits inside upstream
  files; a rebase that only re-adds new files is nearly free.
- **Silent behavior drift.** Upstream changes semantics (recovery, import, relink) that our cloud
  rules depend on. Mitigation: the web test suite (`cargo test -p filmcraft-web`, 27 tests) and
  the browser gate are the regression net; extend them before each checkpoint.
- **Schema wall.** Until v22 is adopted, upstream projects refuse to open in our build. Mitigation:
  a clear error message with a "save as v19" escape hatch, or an early read-only v22 opener.
- **Bundle size creep.** WebGL2 and fonts add bytes; the 4 GiB build host already needs
  `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`. Mitigation: measure the Brotli size at every checkpoint
  and treat a 10% regression as a blocker.
- **Upstream history rewrites.** Tags are the only stable refs. Never `git merge upstream/main`.
