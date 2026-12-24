# Draft: the page API contract for Phase 0

*Status: **draft, revised after peer review**, 2026-12-24. This specifies PLAN §7.2 P0.2–P0.4 —
API versioning, the event stream and the origin policy — before any code is written. Nothing here
is implemented. Review it, change it, then implement; do not implement and document afterwards.*

## 0. What already exists (read this first)

The page API is not greenfield. Two bridges already ship:

- **In-page API**: `window.filmcraft` (`apps/filmcraft-web/src/api.rs`), same-origin only, built on
  `craft-web-api` from craft-libs.
- **Host bridge**: `?host=parent` (`apps/filmcraft-web/src/host.rs`), which talks to a **same-origin
  parent** over `postMessage` using the shared `craft-web-host` protocol with the `filmcraft:`
  prefix: `filmcraft:ready`, `filmcraft:open` (host → app, `{name, bytes}`), `filmcraft:save`
  (app → host, `{name, saveAs, bytes}`), `filmcraft:dirty`, `filmcraft:failed`. A parent on another
  origin gets no bridge at all — the app falls back to downloads.

This draft extends that protocol; it does not invent a second one.

## 1. Versioning and capability negotiation (P0.2)

Today a host cannot ask what it is talking to. Add one method and one field:

```js
const info = await filmcraft.info({ api: true });
// {
//   apiVersion: 1,                    // integer, bumped on breaking changes
//   build: "cb94057c94b23675",        // the FNV build hash already reported by info()
//   engine: "0.21.1",                 // the product version
//   methods: ["execute", "request", "commands", "uiInspect", "screenshot", ...],
//   events: ["job.*", "project.*", "media.*", "error.*", "perf.*"],
//   limits: { importFileBytes: 536870912, importBatchBytes: 1073741824, importFiles: 1024,
//             hostOpenBytes: 536870912, projectBytes: 268435456 }
// }
```

Rules:

- `apiVersion` starts at 1 with this change. A breaking change (removing or renaming a method,
  changing a result shape) bumps it and keeps the old shape available for one minor product
  release behind an explicit opt-in.
- Additive changes (a new method, a new optional field) do not bump the version.
- `methods` is generated from the same registry that serves `filmcraft.commands()` and the control
  method table, so the list cannot drift from reality.
- `limits` is the single place a host reads the caps. **Only advertise caps that are enforced on
  the path the host will use.** Today the bridge enforces 512 MiB per file / 1 GiB per batch / 1,024
  files (`bridge.rs`), but the page `importFiles` path (`import.rs`) enforces none of them, and
  `importUrl` fetches the whole URL into memory. Either enforce the same limits in
  `import::import_files` before publishing `limits`, or publish `importFileBytes: null` with a
  documented reason. Do not advertise a cap that does not exist.

## 2. Event stream (P0.3)

Replace polling with a subscription that works from both the page and a host frame:

```js
for await (const ev of filmcraft.events({ since: 0 })) {
  // ev = { sessionId: "8f3…", seq: 4213, ts: 1766…, type: "job.progress",
  //        payload: { id, kind, done, total, etaSeconds } }
}
```

Envelope:

| Field | Meaning |
|---|---|
| `sessionId` | New on every page load; `seq` is only meaningful inside one session |
| `seq` | Monotonic within the session; `since` replays from a sequence number |
| `ts` | Wall-clock milliseconds (the page's clock; not a media timestamp) |
| `type` | Dotted name, `domain.action` |
| `payload` | JSON object; documented per type |

First-release types:

- `ready` — payload `{build, apiVersion}`.
- `job.queued` / `job.started` / `job.progress` / `job.finished` / `job.failed` /
  `job.cancelled` — payload `{id, kind, done, total, etaSeconds?, error?}`. Kinds: `export`,
  `proxy`, `render`, `preview`.
- `project.changed` — payload `{dirty}`.
- `project.saved` / `project.recovered` — payload `{path?, name?}`.
- `media.imported` / `media.offline` — payload `{paths, missing}`.
- `error.fatal` / `error.warning` — payload `{message, code?}`.
- `perf.snapshot` — payload `{fps, monitorLagP95Ms, audioUnderruns, decodeMsP95, renderMsP95}`,
  emitted at most once a second while subscribed. This is what the browser gate's two unprobed
  assertions need.

Delivery and liveness rules:

- **There is no engine emitter today.** `Session::pump_jobs` returns a bool and job progress lives
  in atomics; nothing publishes events. Synthesize them by diffing job/autosave state once per
  `logic()` pass and enqueueing only the changes. Do not add a callback layer inside the engine for
  this.
- **Coalesce `job.progress`**: emit at most every 100 ms or every 1 % of `total`, whichever comes
  first. A two-hour export must not produce tens of thousands of envelopes.
- **Batch across the boundary**: one `queueMicrotask` per frame hands JS an array of envelopes;
  today every value crosses Rust→JS through `JSON::parse(to_js(..))` stringification (`api.rs:47`),
  which is fine for calls and wrong for a stream.
- **Overflow**: a bounded per-subscriber buffer (default 256). On overflow, do not silently drop the
  oldest and then invite `since` replay — dropped events are gone. Instead deliver
  `{type: "events.reset", payload: {lastSeq}}` and require the subscriber to resync from a snapshot
  (`request("jobs.list")`, `request("ui.inspect")`). If durable replay is ever needed, persist the
  log in OPFS; do not pretend a ring buffer is a log.
- **Hidden tabs**: the eframe loop is rAF-driven and stops when the tab is hidden, so jobs and
  events stall together. Document it; a host that needs progress while hidden must keep the tab
  visible or poll `jobs.list` on visibility change.
- The stream must not hold the WASM instance alive: unsubscribing drops the buffer.

## 3. Security model (P0.4)

Be precise about the threat model, because the obvious "add a token" does not solve it and a
JavaScript CSP check is not possible.

**Same-origin callers.** Any script running in the same origin as the editor can call
`window.filmcraft`, whatever token exists, because it can read the token from the page. The real
boundaries are:

1. **CSP, shipped by the host.** `packaging/web/_headers` currently sets no Content-Security-Policy,
   so the editor's own static host is exactly the permissive page this section warns about. Add a
   policy to `_headers` (and to `HOSTING.md` for other hosts): `default-src 'self'; script-src 'self'
   'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; connect-src 'self' <api-origin>;
   img-src 'self' data: blob:; worker-src 'self' blob:`.
2. **No CSP introspection.** `document.currentScript` carries no policy and a header-delivered CSP
   is invisible to script, so "refuse to boot when the policy is absent or loose" cannot be
   implemented. The browser gate asserts the header on the served response instead; the app logs a
   warning only when it detects a known-bad condition it *can* see (for example, a cross-origin
   parent without an allowlist).
3. **No ambient authority.** The editor must not carry cloud credentials. A same-origin script that
   can call `filmcraft.execute` can edit the document, but it must not be able to read the user's
   cloud storage: keep cloud tokens in a closure only the cloud module reaches, never on
   `window.filmcraft`.

**Cross-origin hosts.** A host on another origin cannot call the API directly; it uses the existing
`craft-web-host` bridge, extended rather than replaced:

- Keep `filmcraft:ready/open/save/dirty/failed` exactly as they are.
- Add `filmcraft:request` (host → app, `{id, method, params}`) and `filmcraft:reply`
  (app → host, `{id, ok, result|error}`), with a **method allowlist** smaller than the in-page API
  (start with `execute`, `request`, `uiInspect`, `exportLayout`, `applyLayout`).
- Add an origin allowlist at boot: `?hostOrigins=https://a.example,https://b.example` or a
  `data-host-origins` attribute. A message from an origin not on the list is dropped and logged.
- Replies go to `event.source` with `targetOrigin` set to the sender's origin, never `"*"`.
- Every message carries an incrementing `id`; a reply with an unknown id is dropped.

**What a token is still good for.** A page token (`?apiToken=` or `data-api-token`) is a
*capability* that stops a stray bookmarklet from driving an embedded editor. It is not a boundary
against same-origin scripts and must not be documented as one.

**PLAN P0.4's exit criterion is therefore**: a message from a non-allowlisted origin is dropped;
no reply ever uses `targetOrigin: "*"`; the served page carries the CSP header and the browser gate
asserts it.

## 4. Migration policy

- Every change to this contract is a PR that updates `docs/web.md` and the TypeScript declaration
  set together; the declaration set is generated from the method registry, so a missing entry fails
  the build.
- A method removed without an `apiVersion` bump is a release blocker.
- The browser gate asserts `info({api:true}).methods` contains every method the gate itself calls;
  that turns silent API drift into a red build.

## 5. Test plan for the Phase 0 items

| Item | Test | Where |
|---|---|---|
| P0.2 | `info({api:true})` returns `apiVersion: 1`, a `methods` list containing `execute`, and only enforced `limits` | `cargo test -p filmcraft-web` + browser gate |
| P0.3 | A proxy job emits `job.queued` → `job.started` → `job.progress` → `job.finished` with rising `seq`, and progress events are coalesced | web test + gate |
| P0.3 | `perf.snapshot` carries `monitorLagP95Ms` and `audioUnderruns` (the gate's two unprobed assertions) | browser gate |
| P0.3 | Overflow delivers `events.reset`, not a silent drop | web test |
| P0.4 | A message from a non-allowlisted origin is dropped and logged; no reply uses `targetOrigin: "*"` | web test |
| P0.4 | The served page carries the CSP header; the gate asserts it | browser gate |

## 6. Open questions for review

1. Should `events()` also be exposed on the headless `FilmCraftBridge` (per-bridge stream)?
   Recommendation: yes, because automation hosts often hold a bridge rather than the visible editor.
2. Should `perf.snapshot` be push at 1 Hz or pull via `request("perf.stats")`? Recommendation: push
   while subscribed, because the gate and dashboards want a time series, not a poll loop.
3. Is a smaller postMessage method allowlist acceptable, or do hosts need the full surface?
   Recommendation: start small, expand on request with an audit.
4. Multi-tab: two tabs share one OPFS `recovery/snapshot.fcproj` path today and overwrite each other
   every 5 s. Is a Web Lock per project with a leader tab in scope for Phase 0 or Phase 1?
   Recommendation: Phase 1, but design the event `sessionId` now so a host can tell tabs apart.
5. **Revision-checked `execute` (CAS)**: the `dcc-mcp` SDK builds optimistic concurrency out of
   before/after `project.inspect` snapshots and explicitly calls it "not atomic" because the page
   API has no compare-and-exchange. Should `execute` accept an optional `expectedRevision` (from
   `project.inspect` or a `project.changed` event) and reject with `REVISION_CHANGED` when the
   document moved under the caller? Recommendation: yes in Phase 0 — it is small, it closes the
   single most documented integration workaround in the ecosystem, and it composes with
   `project.changed` events.
