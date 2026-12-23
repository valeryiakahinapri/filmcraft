# FilmCraft session handoff

This note records the seam between the completed validation round and a fresh sandbox. It is not
the project roadmap; derive the next work from the user's latest request and [PLAN.md](PLAN.md),
which tracks the user's seven layout items to landed/deferred status and specs the deferred ones.

## Published state

- `origin/main` (the fork) carries: the upstream **v0.21.1 release hotfix** as content, the
  scrub/playback performance round, the header/workspaces round, the a11y/chip fix
  (`923f0423`), and the dock-column test round (the kittest suite green, this commit).
- **The deployed preview runs the new build**: bundle hash `cb94057c94b23675` (wasm-opt'd,
  Brotli'd 12.2 MB), served from `public/filmcraft` by `packaging/web/preview-server.py` on
  :3000 — the Next dev server does not survive this 4 GiB sandbox; start the static one with
  `setsid nohup python3 packaging/web/preview-server.py 3000 /home/z/my-project &`.
  The `?player`, host and `/filmcraft` (redirect) routes all answer.
- The browser gate is **in the repo** at last: `packaging/web/gate-browser.py` (Playwright,
  `--executable` accepts any Chromium). It asserts boot, the viewport × mode rect matrix, the
  layout round-trip and 5 s of playback. Scrub-latency p95 and the audio-underrun count stay
  unprobed until the product exposes them to the page (`perf.stats` exists as a control method;
  the underrun counter lives in `apps/filmcraft-web/src/audio.rs` behind no page API).

## Quality gates that ran on this branch

- **The kittest integration suite is green**: 876 passed, 0 failed, 8 ignored (native,
  `cargo test -p filmcraft-ui-egui --test it`, ~20 min, with SwiftShader-Vulkan snapshot PNGs
  in `FILMCRAFT_UI_SNAPSHOT_DIR`). This was the round's work: ten tests had been failing since
  the foldable-bin round (`18463fb5`, Dec 3) never ran its integration suite — the failures
  were test debt, not product regressions, and are fixed test-side (see the commit message for
  the full list of adaptations).
- `cargo test -p filmcraft-ui-egui --lib`: 417 passed (native, carried over — no lib source
  changed since).
- `cargo test -p filmcraft-engine --lib file_tests`: 8 passed. `cargo test -p filmcraft-web`:
  27 passed (re-run this round on the shared debug build).
- The VLM review of the fresh snapshot PNGs (`download/kittest-shots/`) confirms the header
  stage bar, the Window ▸ Workspaces menus, the Main Edit timeline tab and the bin column all
  render as designed; the known polish debt (truncated clip labels in tight panels, the dark
  seam by the column edge) is exactly PLAN §5 C/E/G.

## Lessons this sandbox taught (carried forward)

1. The sandbox recycles to earlier snapshots: toolchain installs, fetched refs and uncommitted
   work are lost. The toolchain lives under `/home/z/my-project/tools`
   (`RUSTUP_HOME`/`CARGO_HOME`, rustc 1.100.0 + wasm32 + wasm-opt) and survives; PLAN/HANDOFF
   are committed with the round. **Commit and push before any long validation run.**
2. A recycle can leave cargo's `registry/src` in a mixed state ("failed to find X in path
   source" — a cargo internal error): wipe `registry/src` only and retry; the checkouts under
   `git/checkouts` are usually intact (test with `ls .../craft-libs-*/crates`).
3. A 9.9 GB rootfs: `CARGO_INCREMENTAL=0` always for test builds; `.next` (1 GB) and
   Playwright's Chromium are the safe frees; never delete `target/release` mid-build. The
   it-suite build fits with the resume loop (`timeout 500 cargo test --no-run` re-run until
   done, real compile errors detected by `^error` in the log).
4. 4 GiB RAM / 2 CPUs: kill `next dev` before big rustc passes; the release wasm build needs
   `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16` (the documented deviation, commit `4b3cecc5`-era).
5. The suite and a browser do not fit in RAM together — run the gate after the suite, not
   beside it.

## Immediate seam for the next session

1. PLAN.md §5 remains the worklist in the user's numbering: **C** (the collapsible right rail —
   the marquee item), **E** (panel sizing via `DockContent::limits`), **F** (auto-Vertical for
   portrait sequences), **G** (narrow-window reflow). The dock test debt is now paid — touching
   the dock again is safe, and the suite is the regression net.
2. The gate's two unprobed assertions (scrub p95, audio underruns) need the counters
   page-visible first; expose them in `api.rs` when the scrub/audio work continues.
3. The upstream cherry-pick candidates (ui.drag pointer holds, caption scrub grabs, live audio
   mixing off the render pool) are listed in PLAN.md §1 — evaluate them individually.
