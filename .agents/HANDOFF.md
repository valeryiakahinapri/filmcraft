# FilmCraft session handoff

This note records the seam between the completed workflow-stage/UI round and a fresh sandbox.
It is not the project roadmap; derive the next work from the user's latest request and the
public worklists. See [agent context](CONTEXT.md) and the
[WASM/bridge skill](skills/filmcraft-wasm-toolchain/SKILL.md) for durable context and operating
guidance.

## Published state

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

1. The CI dispatch is a dud until billing is fixed: the tag `build-20261129-4ef6eb94` was
   pushed with Actions showing `enabled`, but no workflow run was created (nothing has run
   since 2026-11-26 18:59 UTC). Once the account can start jobs again, push a fresh
   `build-*` tag — that release supersedes the local `build-20261129-c00d5fcf` web build with
   the profile-exact bundle plus the macOS universal DMG. Last round's runner caveats still
   apply — macos-15 queue windows, "Re-run failed jobs" until a runner lands; macos-14 is
   retired, macos-15-large is unavailable to the account. The merge's clearing of the 16
   drift failures also only becomes CI-visible then.
2. The preview serves the released v0.21.0 bytes (hash-verified through the whole chain) at
   `:3000/filmcraft/index.html` with Caddy `:81` proxying to it; the sandbox boot script
   restarts the dev server on recycle, and `index.html`'s `?v=` cache-bust rotates with every
   build. `public/filmcraft/` is the only preview dependency.
3. The 16 pre-existing upstream-drift failures are GONE — the pinned v0.21.0 merge cleared
   them all (full it suite green: 883 passed, 9 shot-only ignored). The old decision between
   rebasing and fixing forward is resolved.
4. Keep the still-open earlier goal in mind: a genuinely hosted web app/cloud workspace demo.
   The cloud PoC is loopback-only and unauthenticated; it is not suitable for public exposure.
   Keep headless work distinct from desktop GUI work.

No separate new PLAN was created: the remaining product direction is already represented in the
repository's roadmap/gap/parity documents. Do not treat this handoff as the full next-session
scope.
