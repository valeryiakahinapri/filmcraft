# FilmCraft agent context

This file captures durable project goals and operating context. Current actionable work belongs in
the [handoff](HANDOFF.md), and broad product plans belong in the repository's roadmap documents.

## Product direction and user requirements

FilmCraft is a Rust-native video editor with a browser/WASM build. The user wants the browser app
and JavaScript bridge to be first-class, including cloud-stored media and a realistic hosted demo.
The stated ambition is a **SaaS offering, not only a local desktop build**; the web build, its
data/file/workspace seams and the hosted backend are therefore first-class product surfaces, not
demos.
Priorities and constraints stated by the user:

- **The cloud backend's media model** (user-provided, 2026-12-25, and the basis of
  `docs/local-media-access.md`): media are immutable objects under revision stacks. An uploaded
  mp4 is one version, never edited in place. Generated media is one asset per take (a re-roll is
  a new asset). All editor edits are non-destructive and applied at runtime on top of the raw
  footage — nothing is baked. If an edit chain ever runs too deep for runtime application, the
  caching decision belongs to the rest of the cloud backend, mostly outside FilmCraft. The
  editor's caches therefore key by content/revision, never by user filename.
- **Feedback-loop style**: the user tests the deployed preview build and files numbered feedback
  items per round (PLAN §8 collects the 2026-12-25 set). Anything we keep tweaking should become
  runtime data, not a recompile (workspaces, panel layouts, tuning knobs).
- Keep the JS bridge as close to CLI parity as browser capabilities allow. Expose operations that
  can be exposed; clearly distinguish browser limits rather than silently omitting behavior.
- Build and test both WASM and native Linux headless paths. Do not spend scope on a desktop GUI.
- Keep the dev profile intact while measuring release optimization. Optimize for practical speed
  and also measure size; do not infer performance from artifact size.
- Provide a cloud workspace for originals and proxy media. A proxy may be cached locally for quick
  playback, with cache refresh when source or proxy content changes.
- The longer-term demo goal is an immediately usable browser app, a demo project with video/audio
  and proxy media, and either local browser export or a headless cloud export of the original
  source resolution. The cloud PoC is not itself a production SaaS backend.
- Use rounded-corner styling in FilmCraft's own visual language. Reference projects may inform
  general design concepts, but do not copy their code, artwork, icons, or branding.
- When taking upstream changes, pin to an official release tag (for example `v0.21.0`). Never
  merge or rebase onto a nightly or a random `main` commit whose quality is unknown; this rule is
  also recorded in the wasm-toolchain agent skill.
- Preserve tested work, report what actually ran, and publish requested artifacts to a feature
  branch; never push directly to `main`.

## Architecture and operating facts

- The browser editor is `apps/filmcraft-web`; it compiles the shared Rust engine to
  `wasm32-unknown-unknown`. `cargo xtask web` builds the static site in `target/web/dist`.
- `window.filmcraft` drives the visible editor. `filmcraft.createBridge()` creates an independent
  headless engine session for script/host use; avoid confusing its project state with the visible
  document.
- Visible-editor layout export/apply also belongs to `window.filmcraft` and the UI control channel,
  not the headless bridge. Its versioned JSON profile preserves the dock tree and layout-related
  panel state, uses viewport-relative floating geometry, and excludes document-specific timeline
  zoom/scroll and native monitor placement.
- The browser filesystem uses virtual files/Blob-backed media and OPFS for recovery/cache. The
  documented cloud API lives in `apps/filmcraft-web/src/cloud.rs`; the Rust PoC service lives in
  `apps/filmcraft-cloud`.
- The cloud PoC is unauthenticated and loopback-only. Do not expose it on a network or treat it as
  secure storage. Production needs authenticated authorization, tenant/workspace isolation, HTTPS,
  quotas, and production object storage. Proxy transcoding and a cloud headless render service are
  separate capabilities; verify their presence before promising them.
- Native builds and web builds have different OS and threading capabilities. Keep native
  parallelism target-specific; the web build is single-threaded unless atomics support is
  deliberately built and deployed.
- WASM artifacts, native build outputs, installed tools, and running servers are ephemeral across
  sandbox changes. Re-bootstrap from checked-in manifests/docs and fetch the branch from GitHub.
- **Backups**: GitHub `origin` (`valeryiakahinapri/filmcraft`) is primary; a private GitLab mirror
  (`gitlab.com/ansgareutychisC/filmcraft-mirror`) is the redundant copy, pushed with the PAT kept
  at `/home/sync/gitlab_pat.txt`. The GitLab WAF rejects roughly one request in three with 403;
  retry with backoff instead of treating it as a credential failure.

## Current published state

`main` on the fork carries, in order: the bridge/cloud/UI rounds (including the WASM encoder
thread-pool exclusion; native keeps it via target-specific features), the cumulative
UI/layout/menu/scrub/theme work with its review rounds, the workflow-stage header round, the
pinned upstream `v0.21.0` merge with the style/layout feedback round on top, the 2026-11-30
revert of that round's corner pass and panel-menu button back to the previous release's 6 pt
card geometry (`6bd9fa2d`), and the same day's restoration of the scrub-latency source the
rollback had eaten (the unified `ScrubLatch` round). Run `git log --oneline upstream/main..HEAD`
for the current list; hashes in older notes are stale by design.

The published web bundle is the GitHub release for tag `build-20261130-6bd9fa2d` (FilmCraft
0.21.0, local web-only build; HANDOFF.md records the build note and the `codegen-units`
deviation forced by the 4 GiB build host). That bundle carries a first scrub-latency pass
(unified scrub latch, monitor drag bar behind the timeline's web scrub gating, pump tick
budget) that was built beyond the tagged commit — a sandbox rollback lost its source before it
could be committed, and the release body discloses this; the source has since been restored as a
follow-up commit on `main` (re-done from the documented design, gated by its own round's
tests). Release assets are the artifact store now; the superseded 0.20.1 zip and `.br`
remain under `packaging/web/` for history. The fork's
`.github/workflows/artifacts.yml` (tag-triggered) builds the unsigned macOS universal DMG
(Kokoro voices, craft fonts, ad-hoc signed) plus the profile-exact web bundle and publishes
them as a GitHub release with the workflow's own token — no Apple certificate exists on the
fork, so Gatekeeper needs an explicit first-launch open. Actions availability is subject to the
account's billing status (it was disabled for a window around 2026-11-29 and re-enabled after).

As of 2026-12-24 the fork's `origin/main` also carries the SaaS-readiness analyses:
`docs/web-saas-gap-analysis.md` (33 gaps, four phases), `docs/upstream-port-plan.md` and
`docs/fork-survey.md`. Upstream has cut no release since `v0.21.1` (2026-12-07); its `main` is
4,072 commits past our merge base and writes project schema **v22** while our build writes v19,
so projects from an upstream desktop build are refused until the next checkpoint. The deployed
preview bundle is `cb94057c94b23675` (WASM 53.9 MB, Brotli 12.2 MB).

The release pipeline applies Binaryen `-O2` after wasm-bindgen when available. The size
reduction combines WebGPU-only dependencies and omission of optional Noto Serif in the browser;
it is not a per-module profile. A short local Node H.264 comparison measured warm O2 samples at
about 477 ms and O3 at about 485 ms; this is workload-specific, not a general benchmark. Browser
scrubbing pulls every lever in code (every scrub surface keys on one shared latch aged once per
UI pass; see docs/web.md): 15 fps / ½-resolution requests, a 6 ms pump budget, deferred
thumbnail work, a zero budget for stepped jobs, no scrub audio — and, since 2026-12-01, real
480p decodes: imported movies get an automatic H.264 480p proxy (stepped job in the browser,
OPFS-cached and content-tagged), and a scrub drag's Program frames are keyed as scrub previews
that read attached proxies (forced, whatever the Toggle Proxies button says) and skip standard
effects. Both behaviours are Preferences ▸ Media switches the web build turns on and anything
can turn off; `media.enableProxies` stays the everywhere switch. Engine-level baselines exist
(2026-11-30 smoke: 345 fps sequential software H.264 decode at 640×360, ~23 ms per scrub render
after the first seek, 1.9 % cache hit on random scrub; and the committed `h264_scale_profiling`
test: 1080p 10.50 ms/frame, a 0.5-scale request on the same file 10.58 ms/frame still returning
1920×1080 — `FrameRequest.scale` never reaches the H.264 decoder — versus 2.35 ms/frame for a
real 480p file, 4.47×), but the full hot path has not been profiled in a real browser with the
UI running. See
[web build docs](../docs/web.md) for current build and API details, and
[HANDOFF.md](HANDOFF.md) for the quality-gate record and open items. Toolchains, `target/`
output, and any running preview servers are ephemeral across sandboxes; artifacts are in the
releases and in git.

## References

- [WASM and bridge skill](skills/filmcraft-wasm-toolchain/SKILL.md)
- [Bridge capability contract and cloud PoC docs](../docs/web.md)
- [Static hosting requirements](../packaging/web/README.md)
- [Project architecture](../docs/architecture.md)
- [User-facing work lists](../ROADMAP.md), [gaps](../docs/gaps.md), and [target-app parity](../docs/target-app-parity.md)
