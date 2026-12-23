# FilmCraft round plan: layout, scrub performance, and the release checkpoint

This is the working plan for the current round. It records the decisions already made, the design
that was built, what landed and what is deliberately deferred to the next round, in the user's own
numbering. `HANDOFF.md` carries the session seam; this file carries *what* was built and *why*.

## 7. Next phase: SaaS readiness (opened 2026-12-24)

The layout/performance rounds (§0–§6) are done or deferred as recorded above. The next phase is
the program the fork exists for: turning the browser build into a hosted product. Three analysis
documents were produced this round and are the source of truth for this section:

- [`docs/web-saas-gap-analysis.md`](../docs/web-saas-gap-analysis.md) — 33 gaps across runtime
  reach, bridge integration, data/workspace and the SaaS platform, triaged into four phases.
- [`docs/upstream-port-plan.md`](../docs/upstream-port-plan.md) — upstream is 4,072 commits past
  our merge base; the themes, the conflict map and the per-tag runbook.
- [`docs/fork-survey.md`](../docs/fork-survey.md) — 1,364 of 7,956 forks scanned; packaging and
  mobile ports, no SaaS work to lift.

### 7.1 Decisions still open (block Phase 1)

1. **Identity**: external OIDC IdP (recommended) vs owned accounts. Write an ADR before any
   service code.
2. **Storage**: S3-compatible object storage vs a managed media service.
3. **Project unit**: one project per workspace vs a folder tree.
4. **Render pool**: shared queue with per-tenant fairness vs dedicated workers.
5. **Open-source boundary**: which backend parts stay public.
6. **Product name and marks**: `docs/brand/LICENSE-brand.txt` requires a distributed modified
   version to remove the ArtCraft marks and not present itself as an ArtCraft product; the hosted
   build needs a name, domain and icon decision before it is publicly reachable.

All six are drafted as ADR-ready blocks in
[`docs/saas-architecture.md`](../docs/saas-architecture.md) and were peer-reviewed this round
(the review's findings are folded into the documents).

### 7.2 Phase 0 — reach and contract (next session's scope)

| ID | Work | Exit criterion |
|---|---|---|
| P0.1 | Port upstream's WebGL2 fallback (`?webgl`, `?cpu`) and re-measure the bundle | Editor starts on Chrome, Firefox and Safari; Brotli size within 10% of 12.2 MB |
| P0.2 | API version + capability negotiation (`filmcraft.info({api:true})`) | A host can ask for the method list and version |
| P0.3 | Page event stream (`filmcraft.events()`) for jobs, autosave, errors | The browser gate can await a job event instead of polling |
| P0.4 | Origin/auth policy for the page API | A cross-origin or untokenized caller is rejected |
| P0.5 | Expose scrub p95 and audio underruns to the page | The gate's two unprobed assertions run |

The contract for P0.2–P0.4 (method shapes, event types, the same-origin/cross-origin threat model
and the test plan) is drafted in
[`docs/web-api-contract-draft.md`](../docs/web-api-contract-draft.md); review it before coding.

### 7.3 Phase 1 — workspace MVP

Authentication and tenancy (G18), roles and ACLs (G19), object storage with presigned multipart
URLs (G20) and upload sessions (G32), the server-side project record (G13) with a
`revision`/`If-Match` save and multi-tab locking (G31), hard per-workspace caps and tenant-scoped
logs (G23a, G24), TLS/encryption at rest and a backup/DR drill (G25a, G26), schema v22 adoption at
the next upstream checkpoint (G11), host-visible project/job lifecycle (G10), and the product name
and marks clearance (G33).

### 7.4 Phase 2 — media pipeline and history

Cloud transcode on upload (G21) with a durable queue (G22), project packages as `.fcmod` + media
(G12), version history/trash/restore (G14), shared asset library (G15), cloud-aware relink (G17),
observability and audit (G24), diagnostics (G29), PWA shell (G3), memory pressure (G4).

### 7.5 Phase 3 — sell it

Quotas and metering (G23), encryption/retention/GDPR (G25), backup and DR (G26), hosted onboarding
and templates (G28, G16), accessibility (G30), on-demand fonts (G5).

### 7.6 Phase 4 — collaborate

Comments, review links, presence and conflict resolution (G27); touch polish (G2).

### 7.7 Upstream checkpoints (running workstream)

Adopt each official release tag as a content diff, never a history merge. The next checkpoint is
expected to bring schema v22, the `.fcmod` project folder, the control auth handshake and the
WebGL2/font work. Cherry-pick between tags only the items listed in
`docs/upstream-port-plan.md` §3.2, each with its own justification.

## 0. The user's seven layout items — status

1. **Bottom mode bar**: bigger icons + instant hover + the restored layout dropdown + persistence —
   **landed** (30 pt hit / 22 pt glyph stages, a same-frame hover label under the bar, the
   Workspaces popup in the right cluster, and the mode persisted with the layout).
2. **Panel sizing for a typical browser window** (audio mixer taller, bottom strip more room) —
   **deferred**; needs `DockContent::limits` + measured ratios (§5.E).
3. **Collapsible right rail in every mode, with icons** — **deferred**; the marquee item, specced
   in §5.C with the test blast radius that made it next round's work.
4. **The duplicate "Timeline" label** — **landed** (the tab is the active sequence's name; the
   switcher strip appears from two sequences on).
5. **横屏剧 vs 竖屏剧 aspect-aware layout** — **deferred** (auto-Vertical, §5.F).
6. **Detached windows** — **decision recorded: forgo in the browser build** (§2).
7. **Broken layout below minimum size** — **deferred** (export reflow + shell floor, §5.G).

## 1. Upstream checkpoint: the v0.21.1 release hotfix — LANDED

Upstream rewrote its history after our v0.21.0 merge (`2dcb75e50`), so `upstream/main` is 4,072
commits past our merge base — a rebase of the whole fork, not a checkpoint. The latest
release tag, `v0.21.1` (hotfix for #5568), differs from `v0.21.0` by 11 files (+344/−65): media and
proxy paths stored relative to the project file and resolved back through a `FindMedia` policy,
`Project::saved_media_paths`, an `autosave.media.findMedia` preference, and the file tests that
pin it.

**Decision executed**: take the release checkpoint's *content* as a diff — `git diff v0.21.0
v0.21.1 | git apply --3way` — not the rewritten history. On the correct base it applied with
**zero conflicts** (the fork's v0.21.0 content matched the tag exactly in every hunk); the only
settlement was `cargo metadata` bumping the fork-only `filmcraft-cloud` line in the lock. Both
hotfix tests pass (`media_paths_are_stored_relative_to_the_project_file`,
`a_project_file_copied_away_from_its_media_still_finds_it`).

Upstream `main`'s scrub/drag fixes (`351c2f50c` ui.drag pointer holds, `a4524f2e3` caption scrub
grabs, `fe39a1b0d` live audio mixing off the render pool) remain cherry-pick candidates, to be
evaluated individually.

## 2. Detached windows: forgo in the browser — DECIDED

`documentPictureInPicture.requestWindow()` is an always-on-top, same-origin window with arbitrary
DOM — but Chrome/Edge only (MDN: "Limited availability"), and it cannot share the WASM instance.
Piping the canvas out (`captureStream()` → `<video>` in the popout) works without a second engine
instance but needs a second render target per detached panel. Desktop already has panels in their
own OS windows. **The browser build forgoes detached panels**; the documented route, should it be
wanted later, is Document Picture-in-Picture hosting a `<video>` fed by `captureStream()` from a
dedicated OffscreenCanvas target.

## 3. Scrub and playback performance — LANDED

The base already carried the unified scrub latch (every scrub surface gates the Program preview)
and a pump that defers background work during a drag. What was missing — and what landed:

1. **Sound before picture** (`apps/filmcraft-web/src/lib.rs`): the audio pump runs first in the
   logic pass, before the frame pump and the export pump can spend the pass's time on the single
   UI thread.
2. **An adaptive audio lead** (`apps/filmcraft-web/src/audio.rs`): `BLOCK` 2048 → **1024** (one
   block per pass at 60 Hz); the lead starts at 0.35 s and steps up a rung (0.35 → 0.5 → 0.75 →
   1.0 s, cap 1.0 s) after 2 underruns inside 1 s (cooldown 1 s), and back down after 20 s clean
   with the queue never below 60 %. A cold start's hiccup does not count against the next play.
3. **An underrun counter** (`web/audio-worklet.js` + `Handle::underruns()`): the worklet counts
   the frames it could not fill; surfaced through the host info (`audioUnderruns`, `audioLead`).
4. **`AudioOut::lead_s()`** (trait hook, desktop `None`): the frame pump's budget drops to its
   one-job floor while the lead is short (`FilmcraftApp::audio_lead_short`, < 50 ms) — a dropped
   frame instead of a dropped block of audio.
5. **A whole-job cost EMA** (`frames.rs`, `Shared::scrub_cost`): every non-background job updates
   a running estimate of what a frame on screen costs, *source time included* (`render_cost`
   counts playback prefetch only and leaves the source out).
6. **A cost-following scrub ladder** (`monitor.rs`): the wasm scrub resolution is no longer a
   fixed 0.5 — `SCRUB_SCALES [0.75, 0.5, 0.375]`, one rung coarser per 9 ms of measured cost
   (never above the monitor's own scale) — and the request interval derives from the same
   measurement (`cost × 1.5`, clamped 1/60…1/8 s; 1/15 s before the first measurement).
7. **One worker on wasm** (`frames.rs::default_workers`): the playback plan assumed three parallel
   workers that do not exist; `workers = 1` on wasm.

Explicitly rejected (review finding): a "steal the frame when it would overrun the budget" rule.
On wasm the decision is unobservable at pump time, and a wrong predictor freezes the picture while
the playhead keeps moving; the one-job floor plus the adaptive ladder is the sound version of
"never get behind".

## 4. Header and persistence — LANDED

1. **The stages read at a glance**: 30 pt hit rects, 22 pt glyphs (was 26/16), 7 pt pitch. Hover
   answers on the same frame — the tint plus the stage's name painted under the bar on the
   tooltip band, clamped to the header, no tooltip delay to wait out.
2. **The Workspaces popup** (right cluster, `Icon::Workspaces`, `header.workspaces` automation):
   every workspace with the current one checked, then Save Changes / Save as New… / Edit… /
   Reset to Saved Layout — the Window ▸ Workspaces list's wording, one click closer, reset-last.
   The Quick Export anchor moved out one button (now the sixth from the right).
3. **The mode persists with the layout** (`WorkspacePrefs.last_mode`): written on close by
   `remember_layout` (skip-if-unchanged guard covers the mode), restored at launch with
   old-file tolerance (absent/unknown → default Edit). Unit-tested round trip.
4. **One Timeline label**: the panel's tab is the active sequence's name
   (`SeqTabs::active_name`), the plain "Timeline" with none open; the switcher strip appears from
   two open sequences on. The integration tests were adapted to the new behaviour.

## 5. Deferred work — the next round's spec

**C. The collapsible right rail (item 3)**: an end-edge `Node::Dock { side: Side::End, columns }`
in each Edit workspace root (craft-ui requires the dock at the root's end edge —
`hsplit(_, old_root, dock)`; the rail's width comes out of the whole bottom strip), `iconic:`
true at width 44. `PanelKind::icon()` + `FilmContent::paint_icon` (pictograms, not the letter
fallback); the same icon beside the ≡ button when the panel is open. **Before it ships**:
`LayoutExt::visible_panels` walks past `Node::Dock` today — fix or keyboard cycling and layout
capture drop rail panels; a rail panel is `PanelState::Open`, never `Front` — audit `is_visible`
callers (`tests/it/properties_scroll_ui.rs`, `clip_dialogs_ui.rs`, `deselect_ui.rs`); `Hit::Icon`/
`Hit::Collapse` need automation ids (`register_dock_hits` skips them); `dock_style()` must set
`iconic_width: 44.0`. Import/Export are not `DockArea`s — hand-paint a rail or embed a root dock,
decide first.

**E. Panel sizing (item 2)**: implement `DockContent::limits` (craft-ui floors every group at
`min_pane: 40` + tab height; our override is the missing piece), then re-tune the workspace
ratios against measured panel rects at 1440×900 and 1280×800. The bottom strip's share is
`Ratio(0.29-0.30)` ≈ 344 pt at an 800 pt body — tune only after measuring (fixed 260/150 pt
floors would never engage at the reference viewports).

**F. Aspect-aware layout (item 5)**: auto-select the `Vertical` workspace for portrait sequences
(height > width) with a preference to disable. Guard: `Event::OpenSequence` fires on every
open/revert/recover — only switch a built-in, untouched workspace (a customised layout must not
be clobbered).

**G. Narrow windows (item 7)**: the export screen's `mid` column inverts below 668 pt (300
fixed + 360 min + 8 gaps): reflow the queue into a tab below 1000 pt, stack below 820 pt; the
Import screen's four 260 pt cards (1112 pt with margins) need a wrap. The conservative fallback
is a shell floor at 1024×640 with horizontal scroll — spike early (a scrolling body rect
interacts with craft-ui's `float_bounds`/hit testing in screen coordinates).

**I. Test harness**: the browser gate is **committed**: `packaging/web/gate-browser.py` (Playwright,
`--executable` accepts any Chromium). It asserts boot, the viewport matrix (1920×1080, 1440×900,
1280×800, 1024×640, 900×560) × mode rect validity (no inverted rect, nothing outside the window),
the layout round-trip (`exportLayout`/`applyLayout`) and 5 s of playback (frames shown, fps meter
alive). Still unprobed — blocked on product, not harness: the scrub-latency p95
(`perf.stats.monitor` lag p95 < 150 ms, never > 400 ms; `perf.stats` is a control method but the
monitor-lag histogram is not page-visible) and the audio-underrun assertion over a 5 s playback
(the §3.3 counter exists in `apps/filmcraft-web/src/audio.rs` but is not page-visible). Expose
both through `api.rs`/`ui.inspect` when that work resumes.

**J. Rebuild + deploy — DONE**: the bundle was rebuilt and deployed as hash
`cb94057c94b23675` (Brotli 12.2 MB) with the a11y/chip fixes; the preview serves it through
`packaging/web/preview-server.py` (the Next dev server does not survive the sandbox), and
`packaging/web/deploy-preview.sh` is the repeatable path for the next rebuild. The browser gate
(§5.I) runs against it.

## 6. Validation record for what landed

- **The kittest integration suite (`tests/it`) is green: 876 passed, 0 failed, 8 ignored**
  (native, with software-rendered snapshot PNGs via SwiftShader Vulkan). It had not run since
  before the foldable-bin round (`18463fb5`), and ten tests had rotted — all fixed test-side
  this round: dock-tree walkers that stopped at `Node::Split`, Effect Controls tab activations
  (the group fronts Source now), the embedding harness' private driver, the closed-Source
  premise, the narrow-bin-column column-drag setups, the control-drag divider id, and the
  legacy workspace round-trip's dock flattening (the old `Tree` format cannot express a dock:
  it flattens to the tab stacks where they sat, which `workspace_compat` already defined —
  the test now pins that policy).
- `cargo test -p filmcraft-ui-egui --lib`: **417 passed**, 0 failed, 1 ignored (native; carried
  over — no lib source changed in the test round).
- `cargo test -p filmcraft-engine --lib file_tests`: **8 passed** (includes both v0.21.1 tests).
- `cargo test -p filmcraft-web`: **27 passed** (native).
- `cargo check -p filmcraft-ui-egui -p filmcraft-web --target wasm32-unknown-unknown`: clean,
  validated across the earlier rounds of this branch (the test round changes no product source,
  so the deployed bundle stands).
