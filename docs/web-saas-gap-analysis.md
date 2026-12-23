# FilmCraft web → SaaS: gap analysis and triage

*Audit date: 2026-12-24. Audited build: the deployed preview bundle `cb94057c94b23675`
(WASM 53,914,820 bytes, Brotli 12,161,649 bytes). Sources: `apps/filmcraft-web/src/*`,
`apps/filmcraft-cloud/src/*`, `docs/web.md`, `docs/control-protocol.md`, `docs/project-files.md`,
and the round's code reading. This document is the analysis; the work plan it feeds is
[`.agents/PLAN.md`](../.agents/PLAN.md) §7.*

## 1. Why this audit exists

The fork's stated ambition is a SaaS offering, not only a local desktop build. That changes what
"works in a browser" has to mean. A local build can keep everything in one tab, one machine, one
browser profile, and treat storage as a cache. A SaaS build has to answer four harder questions:

1. **Reach** — which browsers and devices can run the editor at all?
2. **Integration** — can another product embed, drive and observe the editor?
3. **Durability** — does a user's work survive tabs, devices, cleared storage and time?
4. **Tenancy** — can many users share one backend without seeing each other's media?

Today's build answers 1 and 2 well for Chrome/Edge on the desktop, answers 3 partially (OPFS
recovery), and does not answer 4 at all (the cloud service is an unauthenticated loopback PoC).
This document enumerates the seams, scores them, and orders the work.

## 2. Capability inventory — what exists today

Status legend: **yes** shipped and tested · **partial** shipped with a known limit · **no** absent.

### 2.1 Runtime and rendering

| Capability | Status | Detail |
|---|---|---|
| WebGPU compositor | yes | eframe WebGPU backend only; `filmcraft.info().backend` reports it |
| WebGL2 fallback | **no** | The fork deliberately built without eframe's WebGL backend (`wgpu_no_default_features`, see `apps/filmcraft-web/Cargo.toml:32`). Upstream now ships WebGL2 with `?webgl` / `?cpu` overrides |
| CPU compositor | partial | The CPU renderer exists for exports and fallback paths, but the browser build has no `?cpu` launch override |
| Threads / atomics | **no** | Single-threaded everywhere; `workers = 1` on wasm; a threaded build needs cross-origin isolation plus a nightly `build-std` toolchain |
| Memory | partial | Blob chunk cache 384 MiB LRU; media copies up to 4 GiB in OPFS; no memory pressure handling beyond quota eviction |
| Startup | partial | `window.filmcraftLoad` reports `wasmMs` / `readyMs`; no streaming-instantiation or code-splitting |
| Bundle size | partial | 53.9 MB WASM, 12.2 MB Brotli; fonts embedded; upstream now serves CJK/Indic faces on demand instead |

### 2.2 Media and playback

| Capability | Status | Detail |
|---|---|---|
| Own decoders (H.264, HEVC, VP9, AV1, ProRes, DNxHR, MJPEG, AAC, Opus…) | yes | Unchanged in the browser |
| WebCodecs hardware decode | yes | H.264/HEVC/VP9/AV1 in MP4/MOV, probed at startup, falls back to our decoder on error |
| WebCodecs hardware encode | yes | H.264 single-pass 8-bit SDR MP4/MOV; declines two-pass/High 10/HDR/MXF |
| HEVC / AV1 export in-browser | **no** | No software encoder and no registered browser encoder; cloud render covers it |
| ProRes / DNxHR export in-browser | yes | Software encoders run inline |
| Audio output | yes | AudioWorklet, adaptive lead 0.35–1.0 s, underrun counter |
| Scrub performance | yes | Unified scrub latch, cost-following ladder, 6 ms pump budget, 480p proxies |
| 480p proxies | yes | Automatic on import, OPFS-cached, content-tagged, scrub-preview keyed |
| Range streaming of remote media | yes | `BlobReader` 1 MiB chunks with read-ahead and `WouldBlock` retry |
| Large-file support | partial | MP4/MOV index-then-samples; Matroska > chunk cache imports slowly; 4 GiB OPFS copy cap |

### 2.3 Files, storage and workspace

| Capability | Status | Detail |
|---|---|---|
| Virtual file table | yes | `/exports`, `/proxies`, bridge-scoped paths; `files()` / `readFile()` |
| File System Access picker | yes | `showOpenFilePicker` where available, else `<input type=file>` |
| Drag and drop | yes | Anywhere on the page |
| OPFS recovery | yes | `recovery/snapshot.fcproj` every 5 s while dirty; media copies in `media/`; proxies in `proxies/` |
| Quota survival | yes | `navigator.storage.persist()`, `estimate()`, oldest-first eviction plan, never evicts `recovery/` |
| Manual cache drop | yes | `filmcraft.storage.evict()` |
| Project open/save | partial | `.fcproj` open; saves are downloads or host-mode writes; no server-side project record |
| Project package (project + media bundle) | **no** | Nothing like `.fcpack`; the host must assemble media itself |
| Version history / autosave versions | **no** | One recovery snapshot; no user-visible versions, no trash, no restore UI |
| Relink / offline media | partial | `FindMedia` policy landed from v0.21.1 (saved media paths, relative-first); no cloud relink |
| Asset library beyond the bin | **no** | No searchable shared library, no tags, no server-side metadata |
| Templates | **no** | No saved project templates, no "new from template" flow (upstream added a Home page) |

### 2.4 Bridge and host integration

| Capability | Status | Detail |
|---|---|---|
| `window.filmcraft` control API | yes | `execute`, `request`, `commands`, `uiInspect`, `screenshot`, `inspect` |
| Engine command parity with CLI/MCP | yes | Same registry and schemas; `createBridge()` headless session |
| Import from files / URLs | partial | `importFiles`, `importUrl`, `openProject`; the **bridge** caps 512 MiB/file, 1 GiB/batch, 1,024 files, but the page `importFiles` path enforces no cap and `importUrl` buffers the whole URL |
| Layout export/apply | yes | Versioned `filmcraft.ui-layout` profile, dock tree, floating geometry, validation |
| Preview player | yes | `?player` mode, `player.load/play/pause/toggle/seek/state` |
| Host mode | yes | `?host=parent`: host hands files in and takes saves back; 512 MiB open cap, 256 MiB project cap |
| Events / push | **no** | Control is request/reply with 16 ms polling; no page-visible event stream for jobs, autosave, errors |
| Job lifecycle API | partial | `jobs.list` / `pumpJobs` on the bridge; no subscription, no cancellation handle on the page API |
| Typed SDK / client library | **no** | The API is hand-written JS bindings; no published TypeScript types or npm package |
| Versioned API contract | **no** | No API version negotiation; a host breaks silently when methods change |
| Auth / origin checks | **no** | Any same-origin script can call the API; no token, no postMessage origin policy |

### 2.5 Cloud PoC (`apps/filmcraft-cloud`)

| Capability | Status | Detail |
|---|---|---|
| Asset upload/download | yes | `PUT/GET /api/v1/assets/{id}/source`, 8 GiB cap, SHA-256 ETag, byte ranges |
| Proxy variants | yes | `PUT/GET /api/v1/assets/{id}/proxy`, `sourceEtag` validation, invalidation on replace |
| Streaming import | yes | `importAsset {mode: "auto"|"prefetch"|"stream"}`; server must answer `206` |
| Local cache of cloud proxies | yes | OPFS filename keyed by source + proxy versions |
| Render queue | yes | One job at a time via `filmcraft-cli` on the host; SSE status events; cancel/remove |
| Capabilities discovery | yes | `GET /api/v1/capabilities` → encoders the host has |
| Authentication | **no** | None; loopback only by design |
| Tenancy / workspace isolation | **no** | One global asset map (`assets.json`) |
| Authorization / roles | **no** | — |
| Quotas / billing | **no** | Only a global 10,000-asset cap and 8 GiB per upload |
| Object storage | **no** | Local filesystem data directory |
| Transcoding | **no** | Proxies must be uploaded; the service does not transcode |
| Job durability | partial | A job that dies with the service is marked failed on next start; no persistent queue backend, no lease/heartbeat |
| Upload sessions | **no** | One-shot PUT; no multipart, no resume after a tab close or network loss, no abort/lifecycle rule |
| Observability | **no** | No metrics, structured request logs, tracing or audit log |
| Encryption at rest / in transit | **no** | HTTP on loopback; no TLS, no server-side encryption |
| Backups / DR | **no** | Manifest backup file only (`assets.json.bak`) |

## 3. Gap analysis by seam

### 3.1 Web runtime and reach (the "can anyone use it" seam)

**G1. WebGL2 fallback is missing — the single largest reach gap.**
The build requires WebGPU. WebGPU is available in Chrome/Edge 113+ and is gradually reaching
Safari and Firefox, but it is not universal, and it is disabled by default in several managed
environments. A SaaS product that renders a black canvas for a paying customer is a support incident.
Upstream already carries the fallback: eframe's `wgpu` feature with a `?webgl` launch override and a
`?cpu` escape hatch, and `index.html` reloads with WebGL2 when WebGPU fails to start. Porting this
means reverting the `wgpu_no_default_features` choice, accepting a larger bundle, and re-measuring
the size/latency trade-off. It is the first thing to do because every other web investment is worth
less if the editor does not start. **This is a targeted port of a few upstream files, not the whole
upstream checkpoint** — it does not wait for the next release tag.

**G2. No touch or small-screen story.**
egui's web build handles pointer events, but the layout assumes a mouse and a desktop viewport. The
plan's §5.G (narrow-window reflow) is the first step; a tablet/phone story needs more: larger hit
targets, no hover-dependent gestures, an on-screen transport, and a decision on whether editing is
supported at all below 1024 px or only review/playback. The fork ecosystem has four independent
touch-first ports (see the fork survey) — evidence the demand exists, not something to copy.

**G3. No PWA/offline shell.**
The app is served as static files; there is no service worker, no install prompt, no offline shell.
OPFS already keeps media and recovery, so an offline-capable shell is mostly packaging work, and it
matters for a SaaS pitch ("keep working on the plane").

**G4. No memory-pressure story beyond quota.**
A 4 GiB OPFS copy plus a 384 MiB chunk cache plus decoded frames can exhaust a low-end device. The
web build has no `memory-pressure` handling, no decoder eviction policy tied to device memory, and
no user-facing "this project is too heavy for this device" message.

**G5. Fonts and internationalization are bundled, not served.**
The 53.9 MB WASM carries the UI fonts. Upstream moved CJK and Indic faces to on-demand assets with
Subresource Integrity checks, which cuts first-load bytes for users who never switch language. Worth
adopting once the bundle is rebuilt for G1, not on its own.

### 3.2 Bridge and host integration (the "can another product use it" seam)

The concrete contract for the first three items (G6, G7, G9) is drafted in
[`web-api-contract-draft.md`](web-api-contract-draft.md): method shapes, event types, the
same-origin/cross-origin threat model and the test plan.

**G6. No event stream.**
Every host integration today polls. Jobs (export, proxy transcode, render), autosave, recovery,
errors and undo/redo boundaries are invisible unless the host asks. A SaaS host needs push:
`filmcraft.events()` returning an async iterator with typed events for `job.*`, `project.*`,
`media.*`, `error`, `perf`. **There is no engine emitter today**: `Session::pump_jobs` returns a bool
and progress lives in atomics, so the stream must be synthesized by diffing job/autosave state once
per `logic()` pass, with progress events coalesced. The contract (envelope, overflow, hidden-tab
behaviour) is drafted in `web-api-contract-draft.md` §2.

**G7. No API versioning or capability negotiation.**
A host written against today's `window.filmcraft` has no way to ask "what version are you, what
methods do you support". Add `filmcraft.info({api: true})` returning an API version and a method
list, and keep method removals behind a deprecation window. Without this, embedding is a
fragile undocumented contract.

**G8. No typed SDK.**
The API surface is large (engine commands, control methods, layout profiles, player, storage,
cloud). Hand-written JS bindings force every host to re-derive types from docs. Publish a generated
TypeScript declaration set (from the command registry and the control schema) plus a small npm
client with retries and event helpers. The `dcc-mcp` fork already wrote a typed browser SDK for its
own use — the demand is real.

**G9. No origin policy for the page API, and no CSP on the shipped host.**
Any script on the same origin can call `filmcraft.execute(...)`, and `packaging/web/_headers`
ships no Content-Security-Policy, so the static host is permissive. A same-origin script cannot be
kept out by a token (it can read the token); the boundary is the origin, enforced by CSP plus a
small host bridge. The right work is: ship a CSP in `_headers`/`HOSTING.md`, gate on it in the
browser gate, and extend the **existing** `craft-web-host` protocol (`filmcraft:ready/open/save/
dirty/failed`) with a request/reply method and an origin allowlist for cross-origin hosts — not a
second protocol. Tokens are capabilities, not boundaries.

**G10. Project and job lifecycle are not host-visible.**
The host can open and save, but cannot list projects, see autosave state, observe job progress
beyond polling `jobs.list`, or cancel a job cleanly. `player.state()` exists for playback only.

### 3.3 Data, file and workspace (the "does the work survive" seam)

**G11. Project format divergence: v19 vs upstream v22.**
Our build writes schema v19; upstream writes v22 (mask colour ranges, MXF component identities,
discrete 7.1). A project saved by an upstream desktop build is refused by our hosted app ("saved by
a newer version"), and vice versa. For a SaaS offering this is a daily support issue: users move
between the desktop app and the browser. Options: (a) adopt v22 at the next checkpoint, (b) add a
read-only tolerance path that opens newer files and warns, (c) stay behind and document the wall.
(a) is the right answer; the migration is upstream's and well-tested.

**G12. No project package / bundle format.**
Moving a project between devices today means moving the `.fcproj` and its media by hand. A package
(one archive with the project, its media or proxies, and a manifest) is the primitive that makes
"save to cloud", "share with a collaborator" and "open on another device" one operation. Upstream is
converging on the same idea from the other direction: the experimental `.fcmod` project folder
(one JSON record per item, content-addressed filenames, a manifest, incremental checkpoints). We
should design the cloud package to be the `.fcmod` folder plus media, not invent a second format.

**G13. No server-side project record.**
The cloud PoC stores assets, not projects. A SaaS workspace needs a project table: owner, name,
schema version, updated-at, thumbnail, media references, sharing. Without it there is no project
list, no "recent projects", no cross-device resume and no billing unit.

**G14. No version history, trash or restore.**
One recovery snapshot is a crash journal, not a history. Users expect named versions, autosave
versions they can browse, a trash bin, and restore. Upstream added auto-save rotation and project
backups on the desktop; the hosted version needs the same semantics server-side.

**G15. No shared asset library or metadata.**
The bin is project-local. A SaaS workspace wants a library: upload once, reference from many
projects, search by name/tag/type, see usage, and delete safely. The cloud PoC's asset map is the
seed of this, but it has no metadata, no search and no reference counting.

**G16. No templates or "new from template".**
Onboarding a new user means an empty timeline. A template gallery (with media) is both a product
feature and a demo asset. Upstream's new Home page is the desktop analogue; the hosted version
should be project templates, not a file picker.

**G17. Media relink is local-only.**
`FindMedia` resolves paths relative to the project on local disk. In the browser there is no path
resolution: media live in OPFS or the cloud. A relink flow that maps offline media to cloud assets
(or asks the user to re-pick) is missing.

### 3.4 SaaS platform (the "can we sell it" seam)

**G18. No authentication or tenancy.**
The cloud service has no users, sessions, tokens, tenants or roles. This is the hard blocker for
any multi-user deployment. Design decision needed: build on an external identity provider (OIDC)
and keep the service token-verifying, or own accounts. Recommendation: external IdP + per-tenant
workspace keys; never store passwords.

**G19. No authorization model.**
Even with authentication, the service needs roles (owner/editor/reviewer/viewer), per-project ACLs,
and a policy for shared links. The data model should carry `owner_id`, `workspace_id` and `acl` from
day one.

**G20. No object storage or CDN.**
Media on local disk does not scale and does not survive a host restart. Production needs S3-style
object storage (or a compatible service), presigned upload/download URLs, and a CDN for proxies.
The PoC's ETag design maps cleanly onto S3 ETags.

**G21. No transcoding or proxy generation in the cloud.**
The PoC requires proxies made elsewhere. A SaaS pipeline must transcode on upload (or on demand):
source → 480p scrub proxy → optional mezzanine, with a job queue and progress. The browser proxy
pipeline is the reference implementation; the cloud needs a worker pool.

**G22. No durable job queue.**
The render queue is in-memory, one job at a time, and loses everything on restart. Production needs
a persistent queue (Postgres `SKIP LOCKED`, Redis, or a managed queue), retries, idempotency keys,
dead-letter handling and per-tenant fairness.

**G23. No quotas, billing or metering.**
There is no usage accounting (storage bytes, render minutes, bandwidth). A SaaS needs metering
events and enforcement points at upload, render submit and export.

**G24. No observability or audit.**
No request logs with tenant/project ids, no metrics, no tracing, no audit trail of who rendered or
deleted what. Required for support and for enterprise buyers.

**G25. No encryption or compliance story.**
Media are plaintext on disk, served over HTTP on loopback. Production needs TLS, encryption at rest,
key management, a data-retention policy, and a GDPR/CCPA deletion path.

**G26. No backup/DR.**
A single data directory and a manifest backup file. Production needs versioned backups, cross-region
or at least cross-zone replication, and a restore runbook that is actually tested.

**G27. No collaboration.**
No comments, review links, markers shared between users, presence, or conflict resolution. This is
the largest product differentiator and the largest engineering item; it should be scoped late, after
tenancy and storage exist.

### 3.5 Product polish that blocks a paid product

**G28. No onboarding or demo project in the hosted build.** The local build ships a demo project;
the hosted build's first-run experience is not designed.

**G29. No error/telemetry surface.** Browser errors are logged to the console; a hosted product
needs a crash report path (`filmcraft.info()` + a report endpoint) and a way for support to ask a
user for a diagnostic bundle.

**G30. Accessibility is partial.** The kittest suite covers roles and names for the main controls,
but there is no audit of the full panel set, no keyboard-only editing story, and no screen-reader
pass. Upstream fixed the header's icon-button roles this month; more of that work is needed.

**G31. No multi-tab story.** Two tabs share one fixed OPFS recovery path
(`recovery/snapshot.fcproj`) and overwrite each other every 5 s; there is no Web Lock, no leader
tab, and no server revision to conflict on. A user who opens the same project twice silently loses
the newer snapshot. Needs: a Web Lock per project, a leader tab that writes recovery, and the
project `revision`/`If-Match` from the architecture doc.

**G32. No upload sessions.** The cloud import is a single PUT. A 4 GB source that loses the tab or
the network starts over; there is no multipart, no resume, no abort and no incomplete-multipart
cleanup. Needs an upload-session resource (init → part URLs → complete/abort) with client-side
per-part checksums.

**G33. Brand and marks are not cleared for a hosted product.** `docs/brand/LICENSE-brand.txt`
requires a distributed modified version to remove the ArtCraft marks and not present itself as an
ArtCraft product. The hosted build is such a version: the name, domain, icon and marketing all need
a decision before public deployment (architecture doc, Decision 6).

## 4. Triage

Scoring: **impact** on the SaaS ambition (1–5), **effort** (S ≤ 1 week, M 1–4 weeks, L > 1 month),
**dependency** (what must land first). Order is by priority, not by section.

| # | Gap | Impact | Effort | Depends on | Phase |
|---|---|---|---|---|---|
| G1 | WebGL2 fallback (`?webgl` / `?cpu`) | 5 | M | targeted upstream port (not the checkpoint) | 0 |
| G18 | Authentication + tenancy | 5 | L | design decision | 1 |
| G19 | Authorization model (roles, ACLs) | 5 | M | G18 | 1 |
| G20 | Object storage + presigned URLs + CDN | 5 | L | G18 | 1 |
| G13 | Server-side project record | 5 | M | G18, G20 | 1 |
| G11 | Schema v22 adoption | 4 | M | upstream checkpoint | 1 |
| G12 | Project package / `.fcmod` + media | 4 | L | G11 | 2 |
| G21 | Cloud transcode / proxy pipeline | 4 | L | G20, G22 | 2 |
| G22 | Durable job queue | 4 | M | G18 | 2 |
| G6 | Event stream on the page API | 4 | M | — | 0 |
| G7 | API version + capability negotiation | 4 | S | — | 0 |
| G8 | Typed SDK / npm client | 4 | M | G7 | 2 |
| G9 | Page origin policy + CSP on the shipped host | 4 | S | — | 0 |
| G31 | Multi-tab locking (Web Locks, leader tab, revision) | 4 | M | G13 | 1 |
| G32 | Upload sessions (multipart, resume, abort) | 4 | M | G20 | 1 |
| G33 | Product name and marks clearance | 4 | S | decision | 1 |
| G14 | Version history, trash, restore | 4 | M | G13 | 2 |
| G3 | PWA / offline shell | 3 | M | G1 | 2 |
| G15 | Shared asset library + metadata | 3 | M | G13, G20 | 2 |
| G2 | Touch / small-screen story | 3 | L | PLAN §5.G | 3 |
| G4 | Memory-pressure handling | 3 | M | — | 2 |
| G5 | On-demand fonts | 2 | M | G1 | 3 |
| G10 | Host-visible project/job lifecycle | 3 | S | G6 | 1 |
| G16 | Templates / new-from-template | 3 | M | G13 | 3 |
| G17 | Cloud-aware relink | 3 | M | G12, G20 | 2 |
| G23a | Hard per-workspace caps + egress alerts | 4 | S | G18 | 1 |
| G23b | Metering and billing hooks | 4 | M | G18, G22 | 3 |
| G24 | Tenant-scoped logs, metrics, audit | 4 | M | G18 | 1 |
| G25a | TLS + encryption at rest | 4 | S | G20 | 1 |
| G25b | Retention and GDPR deletion | 4 | M | G20 | 3 |
| G26 | Backup / DR (versioning, PITR, restore drill) | 4 | M | G20 | 1 |
| G27 | Collaboration (comments, review, presence) | 5 | L | G13, G18, G19 | 4 |
| G28 | Hosted onboarding + demo project | 3 | S | G13 | 3 |
| G29 | Crash/diagnostic reporting | 3 | S | G6 | 2 |
| G30 | Accessibility audit and keyboard story | 3 | M | — | 3 |

### What is deliberately not in the plan

- **Wasm threads.** A threaded build needs a nightly `build-std` toolchain (re-check whether stable Rust
  supports wasm atomics before relying on this), cross-origin isolation headers on every host, and
  a second artifact to validate. The single-threaded cooperative pump is
  now well-tuned; revisit only after profiling shows the UI thread is the ceiling in production.
- **HEVC/AV1 encoding in the browser.** No browser ships a reliable encoder; the cloud render path
  is the answer.
- **Detached panels in the browser.** Decided against in PLAN §2 (Document Picture-in-Picture is
  Chrome-only and cannot share the WASM instance).
- **Mobile-native apps.** The Android/iPad forks in the ecosystem are separate products; the web
  build's job is to be usable on a tablet browser, not to become an app store product.

## 5. Phased roadmap

**Phase 0 — Reach and contract (2–3 weeks).** Port the WebGL2/`?cpu` fallback (G1), add API version
negotiation (G7), the page event stream (G6), and the origin policy + CSP for the page API (G9).
Extend the browser gate to assert the CSP header and to run the boot matrix on Chromium plus
Playwright's Firefox and WebKit builds where the sandbox can install them; where it cannot, record a
manual matrix in `docs/web.md` rather than claiming coverage.
Exit: the editor boots with WebGPU disabled, the served page carries a CSP, and a host can integrate
against a versioned, event-emitting API.

**Phase 1 — Workspace MVP (6–8 weeks).** Pick the identity model (G18), add roles and ACLs (G19),
move media to object storage with presigned multipart URLs (G20, G32), and add the server-side
project record (G13) with list/create/rename/delete and a `revision`/`If-Match` save (G31). Add
hard per-workspace caps, tenant-scoped logs, TLS/encryption at rest and a backup/DR drill (G23a,
G24, G25a, G26). Adopt schema v22 (G11). Clear the product name and marks (G33).
Exit: two users in two workspaces cannot see each other's projects or media; a project survives a
browser restart and a second tab; an interrupted upload resumes.

**Phase 2 — Media pipeline and history (6–8 weeks).** Cloud transcode on upload (G21) with a
durable queue (G22), project packages / `.fcmod` (G12), version history and trash (G14), the shared
asset library (G15), cloud-aware relink (G17), observability and audit (G24), diagnostics (G29).
Exit: upload a 4K source, scrub a 480p proxy within seconds, roll back to any autosave version.

**Phase 3 — Sell it (4–6 weeks).** Quotas and metering (G23), encryption/retention/GDPR (G25),
backup and DR (G26), hosted onboarding and templates (G28, G16), PWA shell (G3), memory pressure
(G4), accessibility (G30). Exit: a billable workspace with enforced limits and a support runbook.

**Phase 4 — Collaborate (open-ended).** Comments, review links, presence and conflict resolution
(G27), touch polish (G2). Only after tenancy, storage and history are stable.

## 6. Decisions to make before Phase 1

1. **Identity**: external OIDC IdP (recommended) vs owned accounts. Affects every route in the
   service and the host page.
2. **Storage**: S3-compatible object storage vs a managed media service. Affects the proxy
   pipeline and the CDN design.
3. **Project unit**: one project per workspace vs a folder tree. Affects the project record, quotas
   and sharing.
4. **Render pool**: one shared queue with per-tenant fairness vs dedicated workers per plan. Affects
   cost and latency SLOs.
5. **Open source boundary**: which parts of the SaaS backend stay in the public fork and which live
   in a private repo. The cloud PoC is public today; production auth and billing usually are not.

Each decision should be written as an ADR under `docs/adr/` once made, in the same style as the
existing ADRs.
