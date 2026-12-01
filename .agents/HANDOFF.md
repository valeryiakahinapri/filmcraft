# FilmCraft session handoff

This note records the seam between the completed workflow-stage/UI round and a fresh sandbox.
It is not the project roadmap; derive the next work from the user's latest request and the
public worklists. See [agent context](CONTEXT.md) and the
[WASM/bridge skill](skills/filmcraft-wasm-toolchain/SKILL.md) for durable context and operating
guidance.

## Published state

- **This round (2026-12-01): the 480p proxy workflow ships — the scrub-latency fix that was
  still missing.** The user reported the a5c50d3d preview "still sluggish" and was right: that
  build gated the *request rate* (15 fps, ½ resolution, 6 ms pump) but every scrubbed frame still
  decoded full-resolution — the committed profiling test proves `FrameRequest.scale` never
  reaches the H.264 decoder, so 1080p decode cost ~10.5 ms/frame whatever the preview asks.
  This round makes the small decode real, plus every other lever:
  - **Stepped proxy jobs.** `media.createProxies` now works on hosts that encode in memory (the
    browser): `Session::pump_jobs` advances one `Exporter` per clip under one job id, chained
    through `NextTask` (a self-consuming continuation — a plain `FnOnce` cannot re-queue itself),
    `SingleSource`/`SteppedProvider` feed each task's temp project, outputs land under `/proxies`
    via `Services::write_file` and `proxies::poll` attaches them exactly as natively. A task that
    fails keeps the outputs already made (the native `break` semantics).
  - **`h264_480p` preset** fits the picture within 480 even-sized lines (H.264 4:2:0 needs both
    sides even; 960×540 → 854×478, not 853.33); media at or under 480 is skipped with a reason —
    a same-size proxy saves nothing.
  - **Forced scrub previews.** `FrameKey::scrub` keys each Program frame asked during a scrub
    drag apart (like `draft`): a forced provider (`MediaPool::proxy_provider`, `ProxyUse::Forced`)
    reads attached proxies whatever the Toggle Proxies button says, and `RenderOptions.effects`
    is off for those jobs, so a drag pays 480p decode plus a bare composite (one placed clip
    takes the direct `to_opaque_srgb8` path). Paused frames, playback, exports and renders never
    show a scrub preview; the release pass re-requests full quality under the ordinary key.
  - **Less refresh while dragging.** The frame pump defers background work (thumbnails,
    `BACKGROUND_PRIO`+) for its whole budget during a drag; stepped jobs get a **zero** budget
    while the latch is live (nothing but the frames on screen) and 12 ms per pass otherwise.
    Scrub audio stays off on the web (as before), and the meters idle while paused.
  - **Two toggles, as asked.** Preferences ▸ Media ▸ "Create 480p proxies on import" (auto ON in
    the web build; content-tagged `<stem>_Proxy <size>-<mtime>.mp4` names, re-import attaches the
    existing proxy, a changed file's stale copies evicted from OPFS and the file table, proxies
    mirrored to OPFS `proxies/` and restored under the paths a recovered project references) and
    "Fast scrub preview (proxies, no effects)" (auto ON in the web build; cross-platform, off by
    default natively). Both are ordinary preferences — turn either off and the full-resolution
    path is what runs. `media.enableProxies`/Toggle Proxies remains the *everywhere* switch.
    The cloud import suppresses the local proxy when it attaches its own.
  - **The wasm H.264 encoder had been broken since the craft-libs move, silently.** The workspace
    root carried craft-video's `threads` feature, which builds a rayon pool at `Encoder::new` —
    wasm32 cannot build even a 1-thread pool, so every H.264 encode on the web failed with
    "cannot build the 1-thread pool" (the per-crate target-gated re-enables in codecs/export/
    platform were written for exactly this and the root entry defeated them). The root feature is
    gone again; native keeps its parallel path through the target-specific entries. The browser
    gate caught it because the proxy pipeline was the first thing to encode H.264 on wasm since
    CI died — the `.mjs` H.264 export test would have caught it too, had it been runnable.
  - **Browser gate on the deployed build** (hash `ba28572e35fabeb5`, wasm 53,633,654 bytes,
    12,030,340 as `.br`, sha256 `6e9dd67b…`, rustc 1.95.0 / wasm-bindgen 0.2.129 / wasm-opt 133
    `-O2` / brotli q11 lgwin 24, the same disclosed `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`):
    wasm instantiates (2.9 s) with only the expected no-adapter rethrow; the bridge catalog is
    still 748 commands; the full proxy pipeline ran in the real browser — import of a
    1920×1080 H.264+AAC clip, `media.createProxies` (h264_480p) as a stepped job pumped between
    frames (**finished in 11.1 s**, 120 pumps), the proxy is 850×478 H.264 High (even sides),
    attached (pump applies finished media jobs itself now) and genuinely what the monitor reads
    (2,862 sampled pixel differences vs the proxies-off frame); and the decode benchmark that
    motivated the whole round, in-browser: **1080p source 16.75 ms/frame (60 fps) vs the 480p
    proxy 4.5 ms/frame (222 fps) — 3.72× faster**.
  - Gates (sandbox): fmt; clippy on the touched crates natively + `filmcraft-web` on wasm32,
    `-D warnings` (the *workspace* clippy needs alsa-dev for the desktop app's cpal, which this
    sandbox cannot install — CI keeps that gate; the sandbox's ffprobe also lacks the APV
    decoder, so `every_builtin_preset_exports_and_ffprobe_confirms` cannot verify APV here:
    972 passed, that 1 env-failure; CI's ffmpeg has APV); engine lib 972+1, ui-egui lib **414**
    (2 new frames tests), the it suite per-module **906 passed, 0 failed** (scrub_latch 5,
    settings 16 with the new switch test). The js-bridge `.mjs` gained the stepped-proxy flow
    (create → pumpJobs → attach → probe 478 lines → pixel-diff) but runs in CI, not this sandbox
    (the wasm debug tree does not fit beside target/debug on this disk).
- **This round (2026-11-30, later that day): the lost scrub-latency source is restored.** The
  first scrub pass whose source the rollback ate (see the incident bullet below) is re-done as a
  real commit from the documented design. One unified `ScrubLatch` (`scrub.rs`): the Timeline
  ruler drag, a monitor's scrub bar and playhead handle, a dragged timecode and the Effect
  Controls / Transition lanes all note it (`FilmcraftApp::note_scrub` — a no-op unless the
  pointer is down, so a click that seeks once keeps its full-quality request), and `scrub_tick`,
  once per UI pass before the panels draw, ages it and clears it on the release pass, so that
  pass's Program request is already the full-quality one. The web's scrub gating (Program preview
  at half resolution and 15 fps) and `frame_pump_budget`'s 6 ms tier key off the latch instead of
  `tl.drag`, so every scrub surface is covered, not only the ruler; `docs/web.md`'s scope note is
  rewritten accordingly. Gates: fmt, wasm clippy (ui-egui lib, `-D warnings`), the lib suite
  (412 passed), the full it suite in per-module batches — 900 passed — and the new
  `tests/it/scrub_latch_ui.rs` (ruler, Program scrub bar, bar click, Effect Controls lane,
  Transition lane) plus the latch unit test. Whole-binary it runs OOM even with `--test-threads=1`
  on this 3.9 GiB box (kittest contexts accumulate across tests in one process): batch per module,
  one fresh process each. On the deployed build the headless browser gate repeated the 11-30
  checks: the wasm instantiates (2.5 s), the bridge catalog is the same 748 commands, an import →
  `file.newSequenceFromClip` → 41-step playhead scrub with 11 `renderFrame`s ran clean (renders
  ~25–30 ms warm, 70 ms first; decode 2.89 ms/sample; `benchmarkDecode` 349 fps at 640×360), and
  the only page error is the expected no-adapter rethrow.
- **The profiling baseline is now a committed, runnable test.**
  `crates/codecs/tests/h264_scale_profiling.rs` (ignored; run with `cargo test -p filmcraft-codecs
  --test h264_scale_profiling -- --ignored --nocapture`) generates 1080p and 480p H.264 clips
  with ffmpeg (the cached `fixture` matrix) and times sequential decoding on fresh sources.
  This box, warm, 120 frames at 30 fps: 1080p 10.50 ms/frame; a 0.5-scale request on the same
  file 10.58 ms/frame — and it still returns 1920×1080, which the test asserts:
  `FrameRequest.scale` does not reach the H.264 decoder, so a half-resolution preview request
  pays the full 1080p decode. A real 480p file decodes at 2.35 ms/frame (4.47× cheaper, against
  a 5.06× pixel ratio). The 480p proxy therefore has to be a separate asset, not a scale hint.
- **This round (2026-11-30): the corner/menu revert and its release.** The user found the 10 pt
  corner re-port of the v0.21.0 round broken ("extremely broken and not acceptable") and the ≡
  panel-menu button left-bound and dead. `main` at `6bd9fa2d` reverts both, measured and fixed
  (the commit message carries the full post-mortem): the card pass measures the group's frame —
  the body's clip rect, strip plus body — so the outline traces the strip top whatever the panel
  padding; `line.border` is pinned to the separator colour so the group's own frame and the
  pass's outline read as one edge; the radius is back to 6 pt; and the ≡ button draws in the
  body's own pass at the strip's RIGHT end (registered after the whole header, so it takes the
  pointer off the grip band beneath it), with no button on the 48 pt rails. The black seam
  header stays, as asked. Gates: ui-egui lib 411, the full it suite in module batches, wasm
  clippy, fmt, and a new card-geometry regression test (`tests/it/card_geometry_ui.rs`) pinning
  the card to the strip top and the button to the strip end.
- **Released: `build-20261130-6bd9fa2d` (local web-only build, still version 0.21.0).** Assets
  `filmcraft-web-0.21.0.zip` / `filmcraft_web_bg.wasm.br` / `SHA-256SUMS.txt`, asset digests
  verified against the local files. Same disclosed `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`
  deviation — wasm 58,901,651 bytes (14,676,465 as `.br`). The preview `public/filmcraft/`
  serves this build (wasm sha `fe5d7adb…`).
- **The sandbox rollback incident — read before touching scrub code.** The session that built
  this bundle had also written a first scrub-latency pass (a unified scrub latch so scrub-driven
  updates apply once per UI pass instead of at every setter; the monitor's drag bar routed
  through the same web scrub gating as timeline drags; a tick-based pump budget; the
  effect/transition control sites on the same latch). The wasm was built with those edits in the
  tree, and the session was interrupted and the sandbox rolled back to a pre-v0.21.0 snapshot
  before they were committed — **that source is lost**. The released bundle therefore carries
  the scrub pass beyond the tagged commit (disclosed in the release body); the working tree at
  `6bd9fa2d` did NOT contain it. That first pass has since been re-created as a real commit from
  the design above (see the restoration round at the top of Published state); the release bundle
  itself is unchanged.
- This round's artifact validation on the shipped bundle: byte-verified build → zip → GitHub
  upload (digests match) → preview; then in headless Chromium (still no WebGPU —
  SwiftShader-WebGPU would not come up in the container even with `--enable-unsafe-swiftshader
  --enable-features=Vulkan` on Chrome 143 and 158): the wasm instantiates, the no-adapter path
  degrades gracefully, the bridge catalog is the same 748 commands, and an engine smoke ran
  clean — import of a real ffmpeg-made H.264+AAC clip, `file.newSequenceFromClip`, a 40-step
  `playhead.set` scrub with 10 `renderFrame`s (avg 23.4 ms/render after a 74 ms first seek),
  `benchmarkDecode` at 345 fps for 96 frames (software H.264, 640×360, `h264Threads: 1`), and
  `perf.stats` sane (133 frames decoded; cache hit rate 1.9 % across 107 requests on random
  scrub — seeks, not throughput, dominate). Those numbers are the scrub round's baseline.
- **This round (2026-11-29): the pinned v0.21.0 rebase and the style/layout feedback.** `main`
  merges upstream release tag `v0.21.0` (the operating rule — release tags only, never a
  nightly or a random master commit — is in CONTEXT.md and the wasm-toolchain skill) and keeps
  the fork's additions: the wasm export gating, the codec probing, the workspace switch on a
  stage click, `ui.layout.*`, and the `LayoutPreset` ported to the new dock API (`Floating`
  now carries id/column/rect(Rect)/native/edge; the preset converts at its serde boundary).
  The merge cleared all 16 pre-existing upstream-drift test failures; the full it suite is
  green (883 passed, 9 shot-only ignored).
- The style feedback round on top: the header sits on the seam colour (not a panel) with the
  macOS traffic-light inset at 80 pt so the stage switch starts at the left edge; the rounded
  dock cards are ported back onto the new `DockArea` API at a pronounced 10 pt, and the craft
  theme itself is FilmCraft's own — `RootEnv` installs a library theme pinning
  `surface.panel/background/chrome/canvas` to `Tokens::panel_bg` (craft-ui's own grey never
  matched) with the same radii, and pins `size.panel_header` so the strip the card pass
  measures cannot drift (`theme::craft_theme`/`craft_sizes`, tested in
  `theme::craft_theme_tests`); Tools and the Audio Meters dock at 48 pt (the meters drop their
  ruler and readout there but keep both channels' bars); the layouts lean out — Assemble
  divides its three top panels evenly with a shorter timeline, the Editing family is
  Effect Controls | Program with the bin full-height right (its neighbours as background tabs,
  Source a menu away, `open_near` falls back to Effect Controls), and Colour/Effects/Audio/
  Captions lose the bottom-left bin the same way. The cloud import prewarms its proxy
  (`import::prewarm`) and the manifest rules run natively (`cloud_rules.rs`,
  `tests/it/cloud_rules.rs` — which caught `127.0.0.1.example.com` passing as loopback).
  Snapshots: `download/stages-v021/{edit,assemble,import}.png` (pixel-verified: seam header,
  panel-coloured strips, corner masks, even thirds).
- **The v0.21.0 round is released: `build-20261129-c00d5fcf` (local web-only build).** The
  `artifacts.yml` workflow could not run for that tag — Actions was disabled by the billing
  interruption exactly when the tag was pushed; the API now reports Actions re-enabled
  (`enabled: true, allowed_actions: all`), and the follow-up tag `build-20261129-4ef6eb94`
  was pushed on the handoff commit to dispatch it — but **it registered no workflow run**:
  despite the enabled flag, no runs have been created for any push since 2026-11-26 18:59 UTC
  (billing still blocks run creation at the account level). Once billing is restored, re-push a
  fresh `build-*` tag for the canonical macOS DMG and the profile-exact web bundle, and prefer
  that release once it lands. The local release carries
  `filmcraft-web-0.21.0.zip`, `filmcraft_web_bg.wasm.br` and `SHA-256SUMS.txt`, built from the
  clean tagged tree with rustc 1.95.0, wasm-bindgen 0.2.129, wasm-opt (Binaryen 133) `-O2` and
  brotli q11 `--lgwin=24` (craft-fonts at `b076417b`, all 13 OFL licences in the zip).
  Disclosed deviation: this 4 GiB build host cannot compile single craft-ui crates at the
  committed `codegen-units = 1` (each needs > 3.5 GiB), so the bundle was built with
  `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`, thinLTO retained — wasm 58,952,887 bytes
  (14,695,909 as `.br`) versus roughly 39 MB / 9.4 MB profile-exact from CI. The 0.21.0 bundle
  lives in the GitHub release only; it was deliberately not committed into `packaging/web/`
  (the release pipeline is now the artifact store).
- Artifact validation on the shipped bundle itself: byte-verified build → zip → GitHub upload
  (asset digests match) → preview `public/filmcraft/` → HTTP-served bytes; then in headless
  Chromium (no WebGPU): the wasm instantiates (~2.8 s), the no-adapter path degrades
  gracefully, the full `window.filmcraft` API is exposed (including the ported
  `exportLayout`/`applyLayout` and upstream's `uiInspect`), and the bridge matches a CLI built
  from the same commit exactly — 748 commands, identical order and every metadata field,
  `describe file.newSequence`, 15 h264 export presets, and a scripted JSON-Lines run. The
  Node `js-bridge.mjs` (nodejs-target glue) variant was not rerun this round: the raw
  pre-bindgen wasm had to be freed for disk; rerun it in CI or on the next warm toolchain.
- Everything is pushed. `origin/main` carries the recovery round, the workflow-stage redesign
  and their fixes; the tag `build-20261126-<sha>` at the tip triggers
  `.github/workflows/artifacts.yml`, which publishes the unsigned macOS universal DMG (ad-hoc
  signed, Kokoro neural voices, craft fonts) and the web bundle (Brotli q11 / lgwin 24) as a
  GitHub release. The earlier `build-20261126-2067bbfb` run failed only at
  `filmcraft-cli --version` in `package.sh` because `download-artifact` drops the executable
  bit; the macos-package job now `chmod +x`es the binaries it places.
- The header is now the DaVinci-style stage switch (commit `02f223a9` and its fixes):
  1. **Home → hamburger everywhere**: the menus fold into the shared, styled, keyboard
     accessible popover (`menus::menu_popover`, the former web-only `web_menu`) at Home's old
     spot. The in-window menu strip is deleted; `ui.show_menu_bar` stays serialised but is
     accepted and ignored (saved layouts and the `ui.layout` channel keep working). This also
     restores the collapsed-menu work that was lost with the branch reset.
  2. **Workflow stages**: Import, Assemble (Film icon → the Assembly layout), Edit, Color
     (new hand-drawn ColorWheel icon), Audio, Overlay (Captions and Graphics), Effects, Export —
     26 pt icon buttons, the active stage lit with the accent icon plus the 2 pt underline the
     text tabs used. A stage is active only when its mode *and* workspace are on. Automation
     ids `header.stage.<id>`; `workspaces_ui::the_workflow_stages_switch_modes_and_workspaces`
     covers the switching.
  3. **The layout dropdown is gone**: the workspaces popup and the caps workspace name are
     deleted from the right cluster; the workspaces stay reachable through
     Window ▸ Workspaces in the hamburger.
- Inside the popover the titles are egui submenu buttons: egui opens them on hover and
  switches on hover natively (#1500's behaviour), so the old `switch_on_hover` compensation is
  deleted. The popover sets `.style(theme::menu_style)`, which its default `MenuConfig` carries
  to every submenu — that is what keeps the 13 pt menu text (#130) after the in-window bar's
  `MenuConfig` went away.
- `timeline_drop_target` matches the caller's viewport (`ctx.viewport_id()`), not hard-coded
  ROOT: a Timeline floated into its own OS window takes drops again (the ROOT filter broke
  `native_windows_ui::a_source_drag_drops_on_a_timeline_in_its_own_window`; every caller passes
  a position in the current pass's viewport).

## Quality gates that ran on this branch

Run in the user's Codespace (`humble-guide-jr94564jjqxqf5gxg`), 4-core, rustc 1.100.0,
craft-fonts at `b076417b`, `FILMCRAFT_REQUIRE_GPU=1`, lavapipe:

- fmt, `clippy -p filmcraft-ui-egui --all-targets -D warnings`, and
  `cargo check -p filmcraft-ui-egui --target wasm32-unknown-unknown` are clean.
- The full `filmcraft-ui-egui` nextest suite: 1195 passed, 16 failed, 9 skipped.
- The Codespace's own repo was audited as the user asked: branch
  `copilot/wasm-export-performance`, clean tree, no stash, nothing dangling — its "cumulative
  changes" is byte-identical to what is on `origin/main` for every UI file. The lost
  menu-collapse work is confirmed gone and has been rebuilt better (see above).
- Visual verification with `FILMCRAFT_UI_SNAPSHOT_DIR` (lavapipe offscreen): the stage switch
  renders correctly in Edit and Import (Edit lit with the underline, all eight icons clean at
  2× zoom — snapshots in the session's `download/stages/`), and the popover cascades
  vertically then horizontally with the 13 pt text and the active workspace checked.

### The 16 pre-existing test failures (not from this branch)

The fork's CI (`ci.yml` → `craft-common-actions` gate at `88148a57`) is red on `main` with 16
`filmcraft-ui-egui` kittest failures. They were **bisected against the pre-recovery base
`32804167`**: all 16 fail identically there, so they pre-date every commit of this branch —
fork drift, most plausibly from the egui 0.37 migration base and/or the embedded craft-fonts'
text metrics (they cluster around text-metrics- and colour-sensitive assertions:
`effect_color_hex_ui` ×2, `graphics_*` ×5, `meters_ui`, `keyframes_ui`, `masks_ui`,
`timeline_trim_ui` ×2, `timeline_drop_ui::floating_panel_blocks_os_drop…`,
`clip_dialogs_ui`, `project_panel_ui`, `scripted::eyedropper…`). Upstream `main` may already
fix them — the +23-commit upstream drift this fork has not taken is the first thing to try
(a deliberate rebase, not a slip). Nothing in this branch's diff touches them.

## Immediate seam for the next session

1. **The scrub round's payload has shipped** (the 2026-12-01 bullet at the top of Published
   state): the 480p proxy pipeline, forced scrub previews, budgeted pumps and the two Media
   switches. What remains of the standing request is *measurement in the visible editor*: the
   browser container has no WebGPU, so the UI never starts and the gate ran through the bridge —
   a machine with a GPU should confirm the in-UI feel (scrub with the proxy attached, effects on
   and off, both settings flipped) with `perf.stats` before/after. The engine numbers are in: the
   in-browser benchmark reads 16.75 ms/frame at 1080p vs 4.5 on the 480p proxy (3.72×).
2. The CI dispatch remains a dud until billing is fixed: a fresh `build-20261201-<handoff-sha>`
   tag is pushed with this round's handoff commit. No workflow run has been created for any push
   since 2026-11-26 18:59 UTC despite Actions reporting `enabled`. Once the account can start
   jobs again, that release supersedes the local web builds with the profile-exact bundle plus
   the macOS universal DMG, and the js-bridge `.mjs` (now covering the proxy flow and the H.264
   export the `threads` bug had broken) runs there for the first time. Last round's runner
   caveats still apply — macos-15 queue windows, "Re-run failed jobs" until a runner lands.
3. The preview `public/filmcraft/` serves **the 2026-12-01 proxy-workflow build** (wasm sha
   `6e9dd67b…`, 53,633,654 bytes, 12,030,340 as `.br`, build hash `ba28572e35fabeb5`), built
   with rustc 1.95.0, wasm-bindgen 0.2.129, wasm-opt (Binaryen 133) `-O2` and brotli q11
   `--lgwin=24`, the same disclosed `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` deviation; the
   GitHub release for `build-20261130-6bd9fa2d` is unchanged.
   The page is at `:3000/filmcraft/index.html` with Caddy `:81` proxying to it, and the sandbox's
   Next config now also maps the bare `/filmcraft` directory URL to the entry document (Next
   serves no directory index for public files). wasm-bindgen and wasm-opt OOM beside the resident
   dev-server stack on this 3.9 GiB box: stop the server for the bindgen → wasm-opt → brotli
   chain and restart it after (`scripts/gate-pipeline-c.sh` in the sandbox), and build with
   `CARGO_BUILD_JOBS=2` — the 4-way jobserver OOM-kills ui-egui's release codegen even at
   codegen-units=16. Only the build outputs rotate in `public/filmcraft/` per round; the
   packaging statics (HOSTING.md and friends) live in the release zips.
4. The 16 pre-existing upstream-drift failures are GONE — the pinned v0.21.0 merge cleared
   them all (full it suite green at the merge: 883 passed, 9 shot-only ignored).
5. Keep the still-open earlier goal in mind: a genuinely hosted web app/cloud workspace demo.
   The cloud PoC is loopback-only and unauthenticated; it is not suitable for public exposure.
   Keep headless work distinct from desktop GUI work.

No separate new PLAN was created: the remaining product direction is already represented in the
repository's roadmap/gap/parity documents. Do not treat this handoff as the full next-session
scope.
