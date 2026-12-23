# FilmCraft SaaS: target architecture and the five open decisions

*Status: **proposed**, 2026-12-24. This document turns the gap analysis
([`web-saas-gap-analysis.md`](web-saas-gap-analysis.md)) into a concrete system shape and records
the five decisions that block Phase 1 of [`.agents/PLAN.md`](../.agents/PLAN.md) §7. Each decision
is written as an ADR-ready block: context, decision, alternatives, consequences. Nothing here is
implemented yet; the cloud PoC in `apps/filmcraft-cloud` remains loopback-only until the identity
and storage decisions are made.*

## 1. System shape

The product splits into five deployables that can ship in sequence. Each one is useful alone; no
step requires the later ones.

```mermaid
flowchart LR
  subgraph Browser["Browser (static site)"]
    UI["FilmCraft WASM<br/>egui + engine"]
    API["window.filmcraft<br/>control + bridge"]
    OPS["OPFS<br/>recovery / media / proxies"]
  end

  subgraph Edge["Edge"]
    CDN["CDN / static host<br/>wasm, fonts, player"]
  end

  subgraph Control["Control plane (new)"]
    AuthN["Auth middleware<br/>OIDC / session"]
    Projects["Project service<br/>records, versions, ACLs"]
    Assets["Asset service<br/>presign, metadata"]
    Queue["Job queue<br/>Postgres or Redis"]
    Meter["Metering / audit"]
  end

  subgraph Data["Data"]
    Obj["Object storage<br/>S3-compatible"]
    DB[("Postgres<br/>projects, users, jobs")]
  end

  subgraph Workers["Workers (new)"]
    Transcode["Transcode workers<br/>480p proxies, mezzanine"]
    Render["Render workers<br/>filmcraft-cli"]
  end

  CDN --> Browser
  Browser <-->|"HTTPS JSON + Range"| Control
  Control --> DB
  Control --> Obj
  Control --> Queue
  Queue --> Transcode
  Queue --> Render
  Transcode --> Obj
  Render --> Obj
  Control --> Meter
```

### 1.1 What stays static

The editor, the bridge and the player stay a static site: one WASM, its glue, fonts and a service
worker. This is a deliberate architectural commitment, not an accident of the current build:

- It keeps the editing surface cheap to serve and cache; a SaaS vendor pays for storage and
  compute, not for streaming a 54 MB module on every edit.
- It keeps the security story small: the editor has no server credentials, no database handle and
  no secret. Everything it does crosses an authenticated, authorized HTTP API.
- It matches the ecosystem: the self-host launchers in the fork survey (`artcraft-web-launcher`,
  `artcraft-in-a-box`) already treat the apps as static artifacts with versioned URLs.

### 1.2 What the control plane owns

- **Identity**: who the caller is (from an OIDC token or a session cookie), never a password.
- **Tenancy**: which workspace the caller acts in; every project, asset and job row carries
  `workspace_id`.
- **Projects**: the project record (name, schema version, updated-at, thumbnail, manifest pointer,
  ACL), its versions, and its trash state. The `.fcproj`/`.fcmod` bytes live in object storage; the
  database stores metadata and pointers.
- **Assets**: upload initialization (presigned PUT), completion, ETag verification, proxy
  variants, reference counting, and metadata (name, type, duration, size, checksum).
- **Jobs**: a durable queue with retries, idempotency keys, per-tenant fairness, cancellation and
  dead-letter handling.
- **Metering and audit**: storage bytes, render minutes, bandwidth, and who did what.

### 1.3 Data flow for the two core journeys

**Upload and edit.** The browser asks the asset service to open an **upload session** (multipart),
receives part URLs, and PUTs the parts directly to object storage with a client-side SHA-256 per
part and for the whole file. The completion call carries the whole-file hash; the service verifies
the parts it can and trusts the client hash only as a claim, never as proof. The service then
enqueues a transcode job; the worker writes a 480p proxy and a content-addressed mezzanine, then
marks the asset ready. The browser imports the proxy (cached in OPFS) and streams the source over
`Range` when it needs full resolution. The project record points at the asset ids, never at URLs.
An unfinished session has an abort and an incomplete-multipart lifecycle rule.

**Render.** The browser posts the project document plus export settings and the asset-id →
media-path map. The service validates the map against the workspace's assets, enqueues a render
job, and the worker runs `filmcraft-cli` with the stored files rewritten into place. Progress is a
job event the browser subscribes to (gap G6); the finished file is served from object storage with
a `Range`-capable URL.

### 1.4 Why `.fcmod` matters here

Upstream's experimental project folder is per-record, content-addressed and incrementally
checkpointed. Those are exactly the properties a multi-device workspace needs:

- **Cheap saves**: write only changed items instead of a whole 256 MiB project.
- **Cheap diffs and versions**: a version is a manifest revision plus the records it references.
- **Partial recovery**: a damaged record does not lose the project.
- **Media-in-place**: the manifest can reference cloud asset ids the same way it references local
  paths today.

The hosted project record should therefore store the `.fcmod` manifest and the asset map, not a
monolithic blob. That is the single most important design alignment with upstream in this plan.

## 2. The five decisions (ADR-ready)

### Decision 1 — Identity: external OIDC IdP

**Status:** proposed. **Recommendation:** external OIDC provider; the service verifies tokens and
never stores passwords.

- **Context:** the cloud PoC has no auth at all (gap G18). A SaaS needs signup, login, session
  management, password reset, MFA, email verification and token rotation. Building that is a
  product in itself and a liability.
- **Decision:** integrate an OIDC provider (a managed IdP, or a self-hosted one for the
  self-hosted edition). The control plane validates issuer, audience and expiry and maps the
  subject to a user row. **For the editor itself use Authorization Code + PKCE with tokens held in
  memory** (an OPFS refresh token is acceptable with the documented theft caveat), because the
  editor is a static cross-origin iframe in the host-integration case and Safari ITP and Firefox
  block third-party cookies — a session-cookie BFF silently loses authentication exactly there. A
  BFF session is allowed only when the editor and the API are deployed same-site. API clients use
  client-credentials or device flows and are **service accounts** with explicit workspace
  membership; there is no user subject to map.
- **Alternatives rejected:** owned accounts with password hashing (wrong risk profile for a small
  team; loses MFA/SSO for free); per-tenant static tokens (no user identity, no audit); a
  session-cookie-only BFF (breaks in cross-origin iframes).
- **Consequences:** every route gains a middleware; the host page gains a login redirect; the
  self-hosted edition can point at any OIDC provider. The user table holds subject, email, name
  and workspace memberships — no password hashes. If a BFF is ever used, its CSRF and `SameSite`
  rules must be written down.

### Decision 2 — Storage: S3-compatible object storage

**Status:** proposed. **Recommendation:** S3-compatible API with presigned URLs; CDN in front of
proxies and the WASM.

- **Context:** the PoC writes assets to a local directory and streams them through the service
  (gap G20). That caps durability, scale and bandwidth, and it puts large media through the API
  process.
- **Decision:** store originals, proxies, mezzanines, renders and project packages in
  S3-compatible storage, under a **tenant-scoped key layout** (`ws/{workspace_id}/{asset_id}/…`)
  with credentials scoped to that prefix. The browser uploads and downloads directly using
  presigned URLs, multipart for anything over a part size, and a CDN for proxies. The database
  stores bucket/key/etag/size, never the bytes.
- **Integrity:** the PoC computes `sha256-<hex>` server-side, which is **not** an S3 ETag (multipart
  ETags are MD5 composites, and with presigned PUTs the service never sees the bytes). Replace the
  assumption with a client-side streaming SHA-256 (the Rust side already depends on `sha2`) sent as
  `content_sha256` on completion and per-part checksums during upload; the service treats it as a
  claim unless it re-reads the object. Add an incomplete-multipart lifecycle rule and an abort
  endpoint.
- **Alternatives rejected:** a managed media service (fastest to start, but locks the transcode and
  render pipeline to one vendor); storing media in Postgres (size and backup cost); local disk with
  NFS (no durability story).
- **Consequences:** the transcode and render workers need read/write credentials scoped to a
  workspace prefix; the CDN needs signed URLs or cookie auth for private media; the proxy
  invalidation keys off content hashes, not S3 ETags.

### Decision 3 — Project unit: one project per workspace, folders optional

**Status:** proposed. **Recommendation:** a project is a first-class record owned by a workspace;
folders are a UI grouping, not an authorization boundary.

- **Context:** the desktop app has a project file and a bin tree; a SaaS also needs list, search,
  quotas, sharing and billing units (gaps G13, G14, G16).
- **Decision:** `projects(id, workspace_id, owner_id, name, schema_version, revision,
  manifest_key, thumbnail_key, created_at, updated_at, deleted_at)`. Every save carries
  `revision` and uses `If-Match`; a stale revision returns `409` with the server's current
  revision, and the client decides to merge or fork. Bins live inside the project record. Shared
  links and ACLs attach to the project. Folders, if shipped, are labels on projects.
- **Storage model:** keep per-record, content-addressed storage **server-side regardless of the
  client format**. `.fcmod` is the interchange shape we want, but it is behind an experimental flag
  upstream; the service must not depend on the client sending it. Store the records the client
  sends, content-addressed, and build the manifest on the server.
- **Alternatives rejected:** folder-as-container (makes ACLs and quotas awkward); no project
  record at all (breaks cross-device resume and billing); last-writer-wins without a revision
  (two tabs silently lose work).
- **Consequences:** the browser's open/save flow gains a project list, a server save and a
  conflict path; the recovery journal stays local and is reconciled against the server record on
  open; the `revision` column is also what multi-tab locking needs.

### Decision 4 — Render pool: one shared queue with per-tenant fairness

**Status:** proposed. **Recommendation:** a single durable queue with per-workspace concurrency
limits; dedicated workers only for enterprise tiers.

- **Context:** the PoC runs one job at a time on the API host (gap G22). A SaaS needs throughput,
  isolation and a cost model.
- **Decision:** jobs are rows in Postgres (`SELECT … FOR UPDATE SKIP LOCKED`) or a Redis stream.
  Each job carries `workspace_id`, `kind`, `priority`, `idempotency_key`, attempts, a deadline and
  a **lease** (`leased_until`, `worker_id`) with a heartbeat. A dispatcher enforces a per-workspace
  concurrency cap and a global cap. Workers are stateless containers that lease a job, run
  `filmcraft-cli`, write the artifact to a key derived from the job id, and renew the lease while
  they run. **Cancellation is a flag the worker polls** (or a control channel); killing a container
  without marking the job leaves a zombie, and an expired lease is what reclaims it.
- **Alternatives rejected:** one worker per tenant (idle cost); in-process rendering (no
  isolation, no scale); a managed queue only (fine, but keep the schema portable); relying on
  process kill alone for cancellation (no lease, no recovery).
- **Consequences:** the service needs a job-event stream (SSE or WebSocket) for the browser; the
  metering events come from job start/finish; a dead letter queue is part of the runbook.

### Decision 5 — Open-source boundary: open client, closed control plane

**Status:** proposed. **Recommendation:** keep the editor, bridge, static packaging and the cloud
PoC public; keep production auth, billing and tenant operations in a private service.

- **Context:** the fork is public and the ecosystem packages it; the SaaS control plane carries
  tenant data, secrets and billing logic (gap G25).
- **Decision:** the public repo keeps everything needed to build and self-host the editor plus a
  reference control plane (the current PoC, cleaned up). The production service is a separate
  private repo that consumes the same HTTP contract. The contract (OpenAPI) is public so the
  self-hosted edition stays viable.
- **Alternatives rejected:** fully open (exposes tenant logic and invites support burden for
  untested deployments); fully closed (kills the ecosystem and the self-host path that the fork
  survey shows is real demand).
- **Consequences:** the API contract becomes a versioned artifact (gap G7); the reference
  implementation must stay small enough to maintain; the private service can move faster than the
  editor.

### Decision 6 — Product name and marks

**Status:** proposed. **Recommendation:** rename the hosted product and remove the ArtCraft marks
before any public deployment.

- **Context:** `docs/brand/LICENSE-brand.txt` is explicit: the ArtCraft name, wordmark and mark are
  trademarks, not open source, and a distributed modified version must remove them and must not
  call itself ArtCraft or present itself as an ArtCraft product. A hosted SaaS built on this fork is
  such a version. The same applies to the domain, app-store listing and marketing.
- **Decision:** choose a product name and domain that do not contain ArtCraft or FilmCraft marks
  beyond the plain-text attribution the license allows ("based on FilmCraft by the ArtCraft team"),
  replace the bundled marks, and keep an attribution page. Record the chosen name in an ADR so the
  rename is a deliberate act, not a gradual drift.
- **Consequences:** the icon, favicon, OG images and any co-branded pages need replacements; the
  self-hosted edition must carry the same change if it is distributed.

## 3. Build order that follows from the decisions

| Step | Deliverable | Depends on |
|---|---|---|
| 0 | WebGL2 fallback, API versioning, event stream, page origin policy | nothing (PLAN §7.2) |
| 1 | Auth middleware + workspace/project tables + object storage for projects and assets + tenant-scoped logs and per-workspace caps | D1, D2, D3 |
| 2 | Multipart upload sessions, asset metadata, proxy transcode worker, job queue + events | D2, D4 |
| 3 | Server save/open with `.fcmod` manifests, version history, trash | D3, step 2 |
| 4 | Metering, quotas, audit, encryption, retention, backups | D5, step 2 |
| 5 | Comments/review links/presence | steps 1–3 |

Rename the product and replace the marks (D6) before step 1 is publicly reachable.

Each step ships behind a feature flag on the hosted page so the static editor keeps working for
self-hosters who never configure a backend.

## 4. Non-goals for the first hosted release

- Real-time co-editing (two users dragging the same clip). Review/comments first.
- A plugin marketplace.
- Native mobile apps.
- Replacing the desktop app's project format with a database-only model; the file remains the
  interchange artifact.
