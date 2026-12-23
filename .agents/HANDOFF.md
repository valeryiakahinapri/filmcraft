# FilmCraft session handoff

This note records the seam between this planning round and the next sandbox. It is not the project
roadmap; derive the next work from the user's latest request and [PLAN.md](PLAN.md), which now
carries the SaaS-readiness program in §7 and the completed layout/performance rounds in §0–§6.

## Published state

- `origin/main` (the fork) carries the upstream **v0.21.1 release hotfix** as content, the
  scrub/playback performance round, the header/workspaces round, the a11y/chip fix, the dock-column
  test round, and this round's three analysis documents:
  - [`docs/web-saas-gap-analysis.md`](../docs/web-saas-gap-analysis.md) — 30 gaps, four phases.
  - [`docs/upstream-port-plan.md`](../docs/upstream-port-plan.md) — the upstream survey and the
    per-tag port runbook.
  - [`docs/fork-survey.md`](../docs/fork-survey.md) — the fork landscape and what to borrow.
- **The deployed preview runs the build `cb94057c94b23675`** (WASM 53,914,820 bytes, Brotli
  12,161,649 bytes), served from `public/filmcraft` by `packaging/web/preview-server.py` on :3000.
  The Next dev server does not survive this 4 GiB sandbox; start the static one with
  `setsid nohup python3 packaging/web/preview-server.py 3000 /home/z/my-project &`. The `?player`,
  host and `/filmcraft` (redirect) routes all answer.
- The browser gate is in the repo: `packaging/web/gate-browser.py` (Playwright, `--executable`
  accepts any Chromium). It asserts boot, the viewport × mode rect matrix, the layout round-trip and
  5 s of playback; scrub p95 and audio underruns remain unprobed until the product exposes them
  (PLAN §7.2 P0.5).

## Quality gates that ran on this branch

- **The kittest integration suite is green**: 876 passed, 0 failed, 8 ignored (native,
  `cargo test -p filmcraft-ui-egui --test it`, ~20 min, SwiftShader-Vulkan snapshot PNGs via
  `FILMCRAFT_UI_SNAPSHOT_DIR`).
- `cargo test -p filmcraft-ui-egui --lib`: 417 passed (carried over — no lib source changed).
- `cargo test -p filmcraft-engine --lib file_tests`: 8 passed. `cargo test -p filmcraft-web`:
  27 passed.
- `cargo check -p filmcraft-ui-egui -p filmcraft-web --target wasm32-unknown-unknown`: clean.
- No product source changed this round (documents only), so the deployed bundle stands.

## Peer review this round

The SaaS documents were reviewed by a fresh-context agent. Its valid findings are folded in; the
next session should not re-litigate them:

- The page API already has a host bridge (`craft-web-host`, `filmcraft:ready/open/save/dirty/failed`,
  same-origin parent). The contract now **extends** it with a request/reply method and an origin
  allowlist instead of inventing a second protocol; a JavaScript CSP check is impossible, so the
  gate asserts the CSP header instead (and `packaging/web/_headers` still needs one).
- The PoC's `sha256-<hex>` is **not** an S3 ETag; with presigned PUTs the server never sees the
  bytes. Uploads need client-side SHA-256, multipart sessions and an abort/lifecycle rule (G32).
- There is no engine event emitter: `events()` must synthesize envelopes by diffing job state once
  per `logic()` pass, with progress coalesced and an `events.reset` on overflow.
- Schema v22 arrives through the `craft-fcproj-format` pin (`33fb95c7`), not a filmcraft patch;
  the checkpoint plan now has a pin-bump gate and a modularity prerequisite (C0).
- Multi-tab (G31) and upload sessions (G32) were missing gaps; both are Phase 1. Brand/marks
  clearance (G33) is a real precondition for a public hosted build.
- `docs/web.md` claimed the bridge import cap was 512 MiB in total; the code says 512 MiB per file,
  1 GiB per batch. Fixed.

## Immediate seam for the next session

0. **Backups**: GitHub `origin` is primary; the redundant mirror is
   `https://gitlab.com/ansgareutychisC/filmcraft-mirror.git` (private, PAT stored at
   `/home/sync/gitlab_pat.txt`). The GitLab WAF returns 403 on roughly one call in three; retry
   with backoff. Push `main` and tags after every milestone.
1. **Start with PLAN §7.2 (Phase 0)**. The first item is the WebGL2 fallback port: upstream
   enables eframe's `wgpu` feature and ships `?webgl` / `?cpu` overrides plus a reload-with-WebGL2
   path in `index.html`; our build deliberately disabled that feature for size
   (`apps/filmcraft-web/Cargo.toml:32`). Expect a bundle-size regression to measure.
2. **Do not start Phase 1 before the ADRs.** PLAN §7.1 lists the five decisions (identity, storage,
   project unit, render pool, open-source boundary) that block tenancy work. Write them as ADRs in
   `docs/adr/` in the existing style.
3. **The upstream checkpoint is a separate workstream.** When the next release tag appears, follow
   `docs/upstream-port-plan.md` §4: content diff, not a history merge. Schema v22 and `.fcmod` are
   the two changes that matter most to the SaaS design.
4. **The gate's two unprobed assertions** (scrub p95, audio underruns) are PLAN P0.5; expose the
   counters through `api.rs` when that work resumes.
5. **The preview may need restarting** after a sandbox recycle: `setsid nohup python3
   packaging/web/preview-server.py 3000 /home/z/my-project &`, then check `/`, `/filmcraft/` and
   `/filmcraft/wasm-module`.

## Lessons this sandbox taught (carried forward)

1. The sandbox recycles to earlier snapshots: toolchain installs, fetched refs and uncommitted work
   are lost. The toolchain lives under `/home/z/my-project/tools` (`RUSTUP_HOME`/`CARGO_HOME`,
   rustc 1.100.0 + wasm32 + wasm-opt) and survives; PLAN/HANDOFF are committed with the round.
   **Commit and push before any long validation run.**
2. A recycle can leave cargo's `registry/src` in a mixed state ("failed to find X in path source"):
   wipe `registry/src` only and retry; the checkouts under `git/checkouts` are usually intact.
3. A 9.9 GB rootfs: `CARGO_INCREMENTAL=0` always for test builds; `.next` (1 GB) and Playwright's
   Chromium are the safe frees; never delete `target/release` mid-build. The it-suite build fits
   with the resume loop (`timeout 500 cargo test --no-run` re-run until done).
4. 4 GiB RAM / 2 CPUs: kill `next dev` before big rustc passes; the release wasm build needs
   `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`.
5. The suite and a browser do not fit in RAM together — run the gate after the suite, not beside it.
6. **Surveying upstream**: a bare single-branch clone (~65 MB) gives exact counts; the GitHub
   compare API caps at 250 commits/300 files and the commits API skips same-timestamp commits, so
   never use it for a decision. See `.agents/kb-upstream-fork-survey.md`.
7. **Surveying forks**: repository search requires `fork:true`; sort by stars for quality and by
   `updated` for activity. Expect packaging, not product code.
