# Fork survey: what 8,000 forks of FilmCraft actually contain

*Survey date: 2026-12-24. Population: `storytold/filmcraft` reports **7,956 forks** and 20,265
stars. We enumerated **1,364 forks** (the top 500 by stars plus every fork pushed since
2026-11-01), classified them by description and topics, and inspected 13 in detail (README,
branches, recent commits, upstream divergence). The helper scripts live in the repo at
[`scripts/survey/`](../scripts/survey/).*

## 1. The short answer

**Almost no fork contains product work we can lift for the web/cloud agenda.** The population is
overwhelmingly packaging and distribution:

| Category | Approx. share | What they are | Value to us |
|---|---|---|---|
| Hosted builds / GitHub Pages mirrors | ~40% | A release ZIP re-hosted, sometimes with a landing page | Deployment and CDN notes; no code |
| Container images / self-host launchers | ~5% | Docker images that serve the official web build | **High** — auth, updates, stable URLs |
| Mobile ports | ~3% | Kotlin/Compose or Swift UI on the Rust engine, or a WebView wrapper | Touch UX lessons; not reusable code |
| AI agent wrappers / skills / MCP servers | ~5% | Claude Code skills, MCP servers, one-click edit panels | Integration patterns; ecosystem demand signal |
| Localizations | ~2% | Thai, Korean and other language forks | i18n coverage ideas |
| Mirrors / snapshots | ~35% | Unmodified copies, often stale | None |
| Derivatives (renamed, closed-source builds) | ~10% | Rebranded web builds, some with extra features | UX patterns (see elzuzu) |

No fork implements accounts, tenancy, object storage, server-side projects or a render farm. The
cloud seam is still ours to build — which is the strategic conclusion of this survey: **the
ecosystem validates demand (self-hosting, mobile, agents) but has not solved the SaaS layer.**

## 2. Notable forks

### Deployment and self-hosting (directly relevant)

**`AurelioB/artcraft-web-launcher`** — 16 stars, 5 forks, active (Nov 2026).
One container serves a launcher and every Craft app's official web build, with verified automatic
updates (checksum-validated), pin/rollback, stable URLs (`/photocraft/` and
`/photocraft/<version>/`), optional sign-in (local accounts, OpenID Connect, HTTP Basic, trusted
reverse proxy) with `user`/`admin` roles, and an admin UI. It stores no documents and cannot open
server folders — a deliberate static-only stance.

*What to take:* the update-verification and pin/rollback model; the OIDC/reverse-proxy auth
patterns; the stable-URL scheme; the "server only serves files" security posture. This is the
closest thing in the ecosystem to a SaaS control plane, and it is packaging-only — a good
reference for our deployment architecture, not for our product backend.

**`sbuchweitz/artcraft-in-a-box`** — 8 stars, active (Dec 2026).
One nginx container with each app in a sub-folder, a tile landing page, `/healthz`, and
`/versions.json`. Every URL is relative so it works under a path prefix. The README is explicit
that HTTPS is required for WebGPU, the clipboard and file-system storage, and that plain HTTP
falls back to WebGL2.

*What to take:* `/versions.json` as a tiny deployment manifest; `/healthz`; the relative-URL rule;
the HTTPS/WebGL2 note for our own hosting docs.

**`linuxserver/docker-craft-apps`** — 13 stars, active (Dec 2026).
The LinuxServer.io container: s6 overlay, PUID/PGID user mapping, weekly base updates. It serves
the apps "web accessible" inside an Ubuntu container.

*What to take:* the operational conventions (user mapping, health checks) if we ever ship a
self-hosted edition.

**`daemonless/crafting-apps`** — 1 star.
Another container image bundling the suite with per-app ports. Low signal.

### Integration and automation

**`dcc-mcp/dcc-mcp-filmcraft`** — 2 stars, active (Dec 2026).
An MCP stdio adapter plus a **typed browser SDK** for FilmCraft Web/WASM and a native headless
engine, in the DCC-MCP ecosystem. It exposes 19 bounded tools on one owned editor document,
validates against the official v0.7.2 web ZIP with a pinned SHA-256, and tests the browser and
native paths separately. It explicitly does not claim desktop GUI control or a cloud GUI.

*What to take:* the shape of a typed browser SDK over `window.filmcraft`; the idea of pinning and
hash-verifying the web artifact an integration runs against; the bounded-tool pattern (19 tools,
one document) as a model for our own hosted automation surface. This is the strongest evidence
that our bridge API needs a typed client (gap G8).

**`jhonsu01/filmcraft-mcp-server`** (6 stars), **`kanishk-gangwar/filmcraft-mcp`** (4 stars),
**`gokalpgecekusu/artcraft-skills`** (152 stars), **`mroxso/artcraft-skills`** (30 stars) — MCP
servers and agent skill packs that drive the CLI or the desktop app. High stars, no web/cloud code.

*What to take:* the command vocabulary agents actually use; a distribution channel if we publish
an official SDK.

### Derivatives with product ideas

**`elzuzu/filmcraft-web-app`** — 0 stars, French, closed-source derivative.
A modified web build with WebGL2 fallback (`?webgl`, `?cpu`), ~47.7 MB wasm, streaming imports,
GIF exports, and a **project package manager that downloads a `.fcpack` containing the project, its
linked media and image sequences**. The README claims no account and no media upload.

*What to take:* the `.fcpack` UX — "download my project with its media" is exactly the package
format our gap analysis calls G12. Note the code is private, so this is a pattern to reimplement,
not to copy.

**`tapanapon-com/filmcraft-th`** — 15 stars, Thai localization fork.
A full-language fork with its own release workflows. Useful as evidence that localization forks
are sustainable, and as a source of Thai strings if we ever ship Thai.

### Mobile ports (demand signal, not code)

**`bearcraft-studios/filmcraft-android`** — 240 stars, the most-starred fork.
A Kotlin/Jetpack Compose reimplementation of the Premiere mobile app on the FilmCraft Rust engine,
with reproducible builds and F-Droid metadata. Not a web build; the engine integration via JNI is
the interesting part.

**`Flabbjaxaren/klipp`** — 14 stars, active (Dec 2026).
A touch-first Android editor on the engine: swipe-to-cut, edge trim with a loupe, pinch to zoom,
scrub with speed ramping, two-finger undo. The most complete answer to "what does touch editing
look like on this engine" in the ecosystem.

**`tzhazuma/artcraft-android`** (33 stars), **`duplexspy/filmcraft-pocket`** (5),
**`XChirxg/filmcraft-android`** (3), **`Milanista86/craft-ipad-apps`** (18) — ports, wrappers and
an iPad hub with `.ipa` packaging. `Milanista86` also maintains a live GitHub Pages hub for all 13
apps.

*What to take:* gesture vocabulary and hit-target sizing for our tablet story (gap G2); nothing
from their code.

## 3. What we should do with this

1. **Do not chase the 8,000.** The distribution long tail is mirrors. Re-run this survey monthly
   with the two queries below and read only the new high-signal entries.
2. **Borrow deployment patterns, not code.** `artcraft-web-launcher` (auth, updates, pin/rollback)
   and `artcraft-in-a-box` (versioned URLs, healthz, relative URLs) are the references for our
   hosting architecture. They also show that "static apps + a thin control plane" is a respected
   posture in this ecosystem.
3. **Treat `.fcpack` as validation, not invention.** A project+media package is a real user need;
   design ours as `.fcmod` folder + media (upstream's direction) rather than a new archive format.
4. **Publish the typed SDK.** `dcc-mcp` built one for itself because we do not ship one. A small
   npm client with types, retries and events would absorb that work and make the hosted API
   legible (gap G8).
5. **Watch the mobile forks for UX, not features.** If we ever do a tablet layout, `klipp`'s
   gesture set is the benchmark to beat.

## 4. Queries to re-run

```text
# recently active forks (repository search, fork:true is required)
filmcraft fork:true pushed:>YYYY-MM-DD        sort=updated

# most-starred forks
filmcraft fork:true                          sort=stars

# forks whose description mentions web/cloud/saas
filmcraft fork:true web in:description
```

Committed helpers: [`scripts/survey/gh_api.py`](../scripts/survey/gh_api.py) (token from the
local git remote, never printed; caches responses under `/tmp/gh-cache`) and
[`scripts/survey/fork_scan.py`](../scripts/survey/fork_scan.py) (enumerate, classify, and ask
the compare API which forks actually run ahead of upstream).

## 5. Deep dive (2026-12-25)

Three sub-agents divided the survey: deployment/self-hosting, modified web builds, and AI/agent
integrations. What follows is the distilled result; the actionable items are linked from
[`.agents/PLAN.md`](../.agents/PLAN.md) §8.

### 5.1 Deployment and self-hosting — the adopt list

Ranked, each with its source:

1. **Ship `_headers`, `.htaccess` and `HOSTING.md` inside every release zip** (vibeclones carries
   upstream's own per-version). Makes any host correct: wasm MIME, the immutable/`no-cache`
   split, the secure-context note. (S)
2. **Cross-checked release verification**: require the GitHub asset digest **and** the release's
   `SHA256SUMS.txt` to agree, refuse otherwise (AurelioB `ops.rs`, sbuchweitz `update.py`).
   Portable into our packaging scripts. (S)
3. **Root `versions.json` + `latest/` redirect stub** (vibeclones): stable URLs and a
   machine-readable version history on plain static hosting. (S)
4. **Hash-URL cache map + dotfile 404 + `absolute_redirect off`** nginx conf
   (sbuchweitz `nginx/default.conf`) as a ready self-host snippet next to our HOSTING.md. (S)
5. **Chunked-gzip wasm with a `fetch` shim for GitHub Pages' 100 MB limit** (Milanista86
   `build_cloud_hub.py`): >20 MB wasm is gzip-split into 18 MB parts and reassembled in a
   `ReadableStream` → `DecompressionStream`, so the loader is unmodified. Only needed if our
   bundle outgrows Pages. (M)
6. **Header smoke tests against the actual served files** (sbuchweitz `tests/smoke.sh`): status,
   MIME, encoding, cache-control asserted per file, run read-only + cap-drop. Extend
   `deploy-preview.sh` with this. (S)
7. **Install-time precompression + version-staged activation** (AurelioB `precompress.rs`,
   symlink-swap `current`, `keep_recently_used` so open tabs never break). Relevant the day we
   self-host updates. (M)
8. **Retention with a reason ledger** (vibeclones `mirror.sh`: unpacked ≈ 2.4× zip, drop oldest
   versions until under cap, record every decision). Prevents an artifacts repo silently filling
   static hosts. (S)

Not worth adopting: linuxserver/docker-craft-apps is a remote-desktop container running native
debs — wrong architecture for a wasm app; daemonless/crafting-apps is port-per-app with `:latest`
refs.

### 5.2 Modified web builds — new divergent forks found

The December landscape scan (1,200 forks enumerated, **58 with commits ahead of upstream**) found
real product forks the first pass missed. Highest relevance to our SaaS agenda:

- **`neelsatyavolu/filmcraft-infocus`** (53 ahead): a cloud client ("InFocus Drive") with team
  editing — sequence locks, project split/merge, a **local media cache with on-demand downloads
  and proxies**, presence and invites. This is the closest thing in the ecosystem to our Phase 1–2
  and needs a dedicated code-read next round (MIT/Apache-licensed: techniques are portable with
  attribution; verify license headers before copying anything).
- **`JMB702/filmcraft`** (90 ahead): `.prproj` import, auto-relink, a live-edit socket, and a
  **review-links web app** (`apps/filmcraft-review-web`) — a hosted review page where comments
  become markers, with a mobile layout. That is our G27 (collaboration) sketched by someone else;
  mine it for the comment→marker model.
- **`elzuzu/filmcraft-web-app`** (compiled distribution, closed source — patterns only, no code):
  the `.fcpack` portable package is a single file with per-asset SHA-256 checks, sequence
  manifests with gaps preserved, `collect` (copy) and `consolidate` (re-encode) modes, A/B
  recovery slots, `media-v2/` OPFS layout, Web-Locks multi-tab ownership, persistent named
  projects, OPFS "disk exports" with a spool and chunked readback, and per-format indexed
  (random-access) imports for WAV/AIFF/FLAC/MP3/M4A. Our G12 (project package) and G31
  (multi-tab) should match or beat this UX.
- **`Suri-jpg/filmcraft`** (37 ahead): an Android tablet port with SAF storage access, a touch
  HUD/radial menu and S-Pen support — the best touch-gesture reference for G2.
- **`hoshima-ut/cutset`** (131 ahead): UX polish, a command palette, a Home screen — the command
  palette is a small, high-value web UX idea.
- **`Madsonk/filmcraft`** (115 ahead): an extension host with seven AI extensions and a Resources
  browser with audio previews and drag-drop assets — a UI pattern reference for our asset library
  (G15).

Reimplement list (clean-room) for the hosted build, ranked: the `.fcpack` package (M–L, our G12),
WebGL2/CPU fallback (S–M, our P0.1), indexed audio imports starting with WAV/AIFF (S–M),
persistent named projects + disk exports with chunked readback (M–L), browser-side proxy batches
(M), and `readFileChunk` on the page API (S — bypasses the 256 MiB read cap for automation).

### 5.3 AI/agent integrations — the SDK comparator

`dcc-mcp/dcc-mcp-filmcraft` is the definitive comparator for our typed SDK (G8): 19 bounded tools
on one owned document, `additionalProperties:false` schemas everywhere, single-flight execution
with `BUSY` on reentrancy, optimistic concurrency (before/after `project.inspect` with a
revision key — explicitly *not* atomic, because the page API has no compare-and-exchange),
per-operation receipts that are never replayed on timeout, a SHA-256-pinned web ZIP served from
loopback with COOP/COEP, and lifecycle-revocation tests that prove identity loss (origin/document
/API object swapped) is irreversible. Its known pains are exactly our contract draft: no event
stream (it polls `jobs.list`), no revision CAS, hidden-tab rAF stalls.

Gaps these projects prove, mapped to the contract draft: events (P0.3), revision-checked `execute`
with `expectedRevision` (new, adopted into the draft's open questions), `info({api:true})` (P0.2),
enforced advertised import limits (P0.2), machine-readable per-command JSON schemas, per-bridge
events, no-replay receipt semantics, and chunked artifact readback. Two harness ideas worth
porting: AutoCut's `agent_contract.rs` — a runtime test asserting every control method, `ui.set`
key and automation id agents rely on (this makes API drift a red build, exactly what our gate
asserts informally); and dcc-mcp's pinned-ZIP loopback harness as a gate fixture.
