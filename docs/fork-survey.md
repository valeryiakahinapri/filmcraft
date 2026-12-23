# Fork survey: what 8,000 forks of FilmCraft actually contain

*Survey date: 2026-12-24. Population: `storytold/filmcraft` reports **7,956 forks** and 20,265
stars. We enumerated **1,364 forks** (the top 500 by stars plus every fork pushed since
2026-11-01), classified them by description and topics, and inspected 13 in detail (README,
branches, recent commits, upstream divergence). Raw counts are in the survey scripts under
`/home/z/my-project/scripts/` (not part of the repo).*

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

The survey scripts (`fork_survey.py`, `fork_details.py`) are in `/home/z/my-project/scripts/`;
they cache GitHub responses under `/tmp/gh-cache` and never print the token they read from the
local git remote.
