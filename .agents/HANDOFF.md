# FilmCraft session handoff

This note records the seam between this planning round and the next sandbox. It is not the
project roadmap; derive the next work from the user's latest request and [PLAN.md](PLAN.md):
§7 is the SaaS-readiness program, **§8 is the testing-feedback round that is the next build
round's scope**, §0–§6 are the completed layout/performance rounds.

## Published state

- `origin/main` carries the prior rounds plus this round's planning artifacts:
  - [`docs/local-media-access.md`](../docs/local-media-access.md) — the local folder cache and
    asset-identity design (hybrid OPFS + opt-in user directory; content-addressed blobs with an
    IndexedDB provenance side-table; peer-reviewed, findings folded in).
  - [`docs/fork-survey.md`](../docs/fork-survey.md) §5 — the three-agent deep dive (deployment
    adopt list, the new divergent forks, the dcc-mcp SDK comparator).
  - [`.agents/PLAN.md`](PLAN.md) §8 — the six feedback items, each with the code finding that
    grounds it (F1 header tooltip, F2 preset apply path, F4 the Program-only scrub gate,
    F5 the wasm scrub-audio flag, F6 the data-driven layout layers).
  - `scripts/survey/` — the committed survey helpers (gh_api.py, fork_scan.py).
- **The deployed preview still runs the build `cb94057c94b23675`** — no product source changed
  this round, so the bundle stands. Start the preview with
  `setsid nohup python3 packaging/web/preview-server.py 3000 /home/z/my-project &` after a
  recycle; check `/`, `/filmcraft/`, `/filmcraft/wasm-module`.
- The browser gate (`packaging/web/gate-browser.py`) is green against the deployed bundle.

## Quality gates that ran on this branch

Unchanged from the last round (no product source changed): it-suite 876 passed / 0 failed /
8 ignored; ui-egui lib 417; engine file_tests 8; filmcraft-web 27; wasm check clean for
`filmcraft-ui-egui` + `filmcraft-web`.

## Immediate seam for the next session

0. **Backups**: GitHub `origin` is primary; the redundant mirror is
   `https://gitlab.com/ansgareutychisC/filmcraft-mirror.git` (private, PAT at
   `/home/sync/gitlab_pat.txt`; re-add the `gitlab` remote in a fresh sandbox — the recycle drops
   it). The WAF 403s roughly one call in three; retry with backoff.
1. **Start with PLAN §8 — the feedback round**, in two workstreams:
   - Header/dock: F1 (drop the painted stage hint, `header.rs:122-128`), F2 (stages apply the
     canonical built-in tree, `set_workspace`/`saved_docking` in `app/window.rs:87` +
     `dock.rs::saved_workspace`), F3 (Edit preset without the left column), and F6's layers 1–2
     (presets as JSON data + the `applyLayout` dev loop) — F6 unblocks F2/F3 iteration without
     recompiles, so do it first.
   - Scrub perf: F4 (extend the scrub gate/ladder/proxy to `Which::Source` — the root cause is
     `monitor.rs:44/54/63` being Program-only; Source scrub-preview keys must be per-item in
     `frames.rs`), and F5 (measure scrub audio via the gate probes before restoring; the flag is
     in `scrub.rs`, the `!cfg!(wasm32)` "allowed" argument).
   Both need the P0.5 counters (scrub p95, audio underruns) exposed to the page — do that first
   inside the scrub workstream.
2. **After F-items, PLAN §7.2 Phase 0** continues (WebGL2 fallback port is P0.1), unless the user
   reprioritizes.
3. **Before Phase 1 design is finalized**, do the code-read of the two forks that already build
   parts of our roadmap: `neelsatyavolu/filmcraft-infocus` (team-editing cloud client) and
   `JMB702/filmcraft` (review-links web app) — PLAN §8 "From the fork deep dive".
4. **Do not start Phase 1 before the ADRs** (PLAN §7.1's six decisions).

## Round-specific notes for the next session

- The six feedback items were *investigated, not implemented* — the user asked for
  planning/investigation this round. §8's "Found" lines are verified code facts with file:line
  references; implement against them, not against memory.
- The local-media design's §7 work items (L1–L8) are Phase 2 additions, *except* that its
  multi-tab (Web Lock) and provenance groundwork overlap G31 — sequence them with Phase 1's
  multi-tab work rather than as a separate push.
- The survey helpers are now committed (`scripts/survey/`); the fork re-scan is one command,
  and the divergence rule (`ahead_by > 0`) separates real forks from mirrors.

## Lessons this sandbox taught (carried forward)

1. The sandbox recycles to earlier snapshots: toolchain installs, fetched refs, the `gitlab`
   remote and uncommitted work are lost. The toolchain lives under `/home/z/my-project/tools`
   (`RUSTUP_HOME`/`CARGO_HOME`, rustc 1.100.0 + wasm32 + wasm-opt); docs and scripts in the repo
   survive with a push. **Commit and push before any long validation run.**
2. A recycle can leave cargo's `registry/src` in a mixed state: wipe `registry/src` only and
   retry; the checkouts under `git/checkouts` are usually intact.
3. A 9.9 GB rootfs: `CARGO_INCREMENTAL=0` always for test builds; `.next` and Playwright's
   Chromium are the safe frees; never delete `target/release` mid-build; the it-suite build fits
   with the resume loop (`timeout 500 cargo test --no-run` re-run until done).
4. 4 GiB RAM / 2 CPUs: kill `next dev` before big rustc passes; the release wasm build needs
   `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`; the suite and a browser do not fit in RAM together —
   run the gate after the suite.
5. **Surveying**: exact counts come from a bare clone, never the compare API (caps at 250
   commits/300 files; the commits API skips same-timestamp commits). Forks need `fork:true` in
   repository search. See `.agents/kb-upstream-fork-survey.md`.
6. **Watch the ripgrep flags**: `rg -rn` is "replace matches with n", not "recursive search" —
   it silently mangles output. Use `rg -n` and let the path be the scope.
