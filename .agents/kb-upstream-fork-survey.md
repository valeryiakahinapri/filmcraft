# Upstream and fork survey method (December 2026)

This kb entry records the method and the raw findings behind
[`docs/upstream-port-plan.md`](../docs/upstream-port-plan.md) and
[`docs/fork-survey.md`](../docs/fork-survey.md). It is reference material, not a work log.

## Counts (exact, from a bare clone)

| Measure | Value | How |
|---|---|---|
| Upstream `main` tip | `5a1dcee991cd920338c7fa9eb81d4581a9d2da61` (2026-12-22) | `git clone --bare --single-branch --branch main` (~65 MB) |
| Commits past our merge base `73031274` | 4,072 | `git rev-list --count 73031274..HEAD` |
| Commits past tag `v0.21.1` | 3,925 | GitHub compare API `v0.21.1...main` |
| Merge commits in that range | 1,323 | `git rev-list --count --merges` |
| Merged PRs 2026-12-07..23 | 513 | `/search/issues` `is:pr is:merged merged:LO..HI` |
| Commits dated after the release | 1,643 | `git rev-list --since` (mixed dates; topology is what matters) |
| Files changed since the merge base | >300 (API cap) | compare API; the clone gives the real `--stat` |

Why the API numbers disagree with the clone: GitHub's commits endpoint paginates by committer date
and can skip commits that share a timestamp (bots commit many at once), and upstream rebases, so
commit dates do not follow topology. Use the clone for counts; use the API only for PR titles and
file lists.

## Theme shares (files changed per top-level dir, 73031274..main)

`crates/ui-egui/src/panels` 9.0%, `crates/ui-egui/tests/it` 11.9%, `crates/engine/src` 11.4%
(+34,366/−3,042 lines), `crates/export/src` 2.5%, `crates/platform/src` 1.4%,
`crates/format/src/project_folder` 0.8%, `apps/filmcraft-web` 24 files (+1,108/−675),
`apps/filmcraft-cloud` 0 files. No crates or apps were added or removed.

## What landed upstream that matters to a SaaS fork

1. **Project schema v22** (mask colour ranges, MXF component identities, discrete 7.1). Our build
   writes v19 and refuses newer files.
2. **Experimental `.fcmod` project folders**: per-item JSON records, content-addressed filenames,
   a manifest, incremental checkpoints, auto-save versions, pack/unpack/inspect/rescue. The same
   shape a cloud workspace needs.
3. **Project import** (`file.import` of another `.fcproj`, one undo step, media referenced in place).
4. **Control protocol auth**: `auth` first frame, token or token file, port 9886,
   `craft_automation::server`, plus `ui.elements` widgetId/value/label, `ui.pick`, file-drag phases,
   `ui.debug.job`, GPU perf counters.
5. **Web**: WebGL2 fallback (`?webgl`, `?cpu`), on-demand CJK/Indic fonts with SRI, `BrowserFiles`,
   recovery and relink fixes, `diag.rs`, `names.rs`.
6. **Engine/product**: Whisper speech-to-text via craft-asr, Lined Script, `.prproj` import,
   Warp Stabilizer, AVIF/OpenEXR, MKV and uncompressed QuickTime export, H.264 High 4:2:2 / HEVC
   4:2:2 decode, QSV/VAAPI/NVDEC/AMF work, Home page, effects-parity pass, Hindi and Traditional
   Chinese catalogs.

## Fork population (1,364 of 7,956 scanned)

- ~40% hosted builds / Pages mirrors; ~35% plain mirrors; ~10% renamed derivatives.
- ~5% containers/self-host launchers: `AurelioB/artcraft-web-launcher` (auth, verified updates,
  pin/rollback, stable URLs), `sbuchweitz/artcraft-in-a-box` (versioned paths, `/healthz`,
  `/versions.json`, relative URLs), `linuxserver/docker-craft-apps` (s6, PUID/PGID).
- ~5% AI agent wrappers / MCP servers / skill packs: `dcc-mcp/dcc-mcp-filmcraft` (typed browser
  SDK + MCP adapter), `gokalpgecekusu/artcraft-skills`, `jhonsu01/filmcraft-mcp-server`.
- ~3% mobile ports: `bearcraft-studios/filmcraft-android` (240 stars, Kotlin UI on the Rust
  engine), `Flabbjaxaren/klipp` (touch-first Android), `tzhazuma/artcraft-android`,
  `Milanista86/craft-ipad-apps`.
- ~2% localizations: `tapanapon-com/filmcraft-th`, `tlsdlftn79/filmcraft-ko`.
- No fork implements accounts, tenancy, object storage, server-side projects or a render farm.

## Reusable patterns (not code)

- `.fcpack`: a downloadable archive of project + linked media + image sequences (seen in
  `elzuzu/filmcraft-web-app`, closed source). Design ours as `.fcmod` + media.
- Update verification with checksums, pin and rollback, stable versioned URLs (web-launcher).
- `/versions.json` + `/healthz` + relative URLs for static hosting (in-a-box).
- A typed browser SDK over `window.filmcraft` with a pinned, hash-verified web artifact (dcc-mcp).
- Touch gesture vocabulary (klipp): swipe-to-cut, edge trim with loupe, pinch zoom, scrub ramp,
  two-finger undo.

## Queries

```text
filmcraft fork:true pushed:>YYYY-MM-DD     # recent forks (fork:true is mandatory)
filmcraft fork:true                       # by stars
repo:storytold/filmcraft is:pr is:merged merged:LO..HI   # PR titles, <=1000/window
```

Committed helpers: `scripts/survey/gh_api.py` (token from the local git remote, never printed;
caches responses in `/tmp/gh-cache`) and `scripts/survey/fork_scan.py` (enumerate + classify +
divergence). The December-25 deep dive added the divergence rule: a fork is a *real fork* when
`compare main...owner:branch` reports `ahead_by > 0`; README claims mean nothing (of 1,200
enumerated, 58 ran ahead — the interesting ones are listed in fork-survey.md §5.2).
