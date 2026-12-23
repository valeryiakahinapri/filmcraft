# Draft: the page API contract for Phase 0

*Status: **draft for review**, 2026-12-24. This specifies PLAN §7.2 P0.2–P0.4 — API versioning,
the event stream and the page origin/auth policy — before any code is written. Nothing here is
implemented. Review it, change it, then implement; do not implement and document afterwards.*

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
//   limits: { importFileBytes: 536870912, importBatchBytes: 1073741824, importFiles: 1024 }
// }
```

Rules:

- `apiVersion` starts at 1 with this change. A breaking change (removing or renaming a method,
  changing a result shape) bumps it and keeps the old shape available for one minor product
  release behind `apiVersion: 1` opt-in.
- Additive changes (a new method, a new optional field) do not bump the version.
- `methods` is generated from the same registry that serves `filmcraft.commands()` and the control
  method table, so the list cannot drift from reality.
- `limits` is the single place a host reads the import/open caps; the docs table in `docs/web.md`
  is generated from it, not hand-maintained.

## 2. Event stream (P0.3)

Replace polling with a subscription that works from both the page and a host frame:

```js
for await (const ev of filmcraft.events({ since: 0 })) {
  // ev = { seq: 4213, ts: 1766... , type: "job.progress", payload: { id, done, total, etaSeconds } }
}
```

Event envelope and types:

| Field | Meaning |
|---|---|
| `seq` | Monotonic per page load; `since` replays from a sequence number |
| `ts` | Wall-clock milliseconds (the page's clock; not a media timestamp) |
| `type` | Dotted name, `domain.action` |
| `payload` | JSON object; documented per type |

First-release types:

- `ready` — the app finished booting; payload `{build, apiVersion}`.
- `job.queued` / `job.started` / `job.progress` / `job.finished` / `job.failed` /
  `job.cancelled` — payload `{id, kind, done, total, etaSeconds?, error?}`. Kinds: `export`,
  `proxy`, `render`, `preview`.
- `project.changed` — the undo stack moved or the document was edited; payload `{dirty}`.
- `project.saved` / `project.recovered` — payload `{path?, name?}`.
- `media.imported` / `media.offline` — payload `{paths, missing}`.
- `error.fatal` / `error.warning` — payload `{message, code?}`; the same text the status bar shows.
- `perf.snapshot` — payload `{fps, monitorLagP95Ms, audioUnderruns, decodeMsP95, renderMsP95}`,
  emitted at most once a second and only while something is subscribed. This is what the browser
  gate's two unprobed assertions need.

Delivery rules:

- Events are buffered per subscriber (bounded ring, default 256; overflow drops the oldest and sets
  `dropped: true` on the next envelope).
- The stream is a plain async iterator over a `ReadableStream`; no WebSocket, no server.
- A subscriber that falls behind more than the buffer gets `error: "events overflow"` and must
  resubscribe with `since: lastSeq`.
- The stream must not hold the WASM instance alive: unsubscribing drops the buffer.

## 3. Security model (P0.4)

Be precise about the threat model, because the obvious "add a token" does not solve it.

**Same-origin callers.** Any script running in the same origin as the editor can call
`window.filmcraft` no matter what token exists, because it can read the token from the page. The
only real boundaries are:

1. **CSP** — the host page must ship a Content-Security-Policy that disallows third-party scripts
   (no `unsafe-eval`, explicit script sources). The editor should document the required policy and
   refuse to boot with a warning when `document.currentScript`'s policy is absent or allows
   arbitrary scripts.
2. **No ambient authority** — the editor must not carry credentials itself. A same-origin script
   that can call `filmcraft.execute` can edit the document, but it cannot read the user's cloud
   storage unless the page also holds a storage token. Keep cloud tokens in a closure that only the
   cloud module can reach, and never expose them to `window.filmcraft`.

**Cross-origin hosts.** A host on another origin cannot call the API directly; it must use
`postMessage`. Add a documented bridge:

```js
// host page
const frame = document.querySelector("iframe#filmcraft");
frame.contentWindow.postMessage({ filmcraft: 1, id: 1, method: "execute",
                                  params: { command: "sequence.razor", params: { seconds: 2 } } },
                                "https://editor.example.com");
window.addEventListener("message", (e) => {
  if (e.origin !== "https://editor.example.com") return;   // allowlist, not "*"
  // e.data = { filmcraft: 1, id: 1, ok: true, result }
});
```

Rules: the editor accepts messages only from origins in an allowlist passed at boot
(`?hostOrigins=https://a,https://b` or a `data-host-origins` attribute); replies go to
`event.source` with `targetOrigin` set to the sender's origin, never `"*"`; every message carries
an incrementing `id`; the method allowlist for postMessage is smaller than the in-page API (start
with `execute`, `request`, `uiInspect`, `exportLayout`, `applyLayout`).

**What a token is still good for.** A page token (`?apiToken=` or `data-api-token`) is useful as a
*capability* for hosts that embed the editor in a privileged page and want to prevent a stray
bookmarklet from driving it. It is not a security boundary against same-origin scripts and must not
be documented as one.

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
| P0.2 | `info({api:true})` returns `apiVersion: 1`, a `methods` list containing `execute`, and `limits.importFileBytes === 536870912` | `cargo test -p filmcraft-web` + browser gate |
| P0.3 | A proxy job emits `job.queued` → `job.started` → `job.progress` → `job.finished` with rising `seq`; an overflow sets `dropped` | web test + gate |
| P0.3 | `perf.snapshot` carries `monitorLagP95Ms` and `audioUnderruns` (the gate's two unprobed assertions) | browser gate |
| P0.4 | A postMessage from a non-allowlisted origin is ignored and logged; a reply never uses `targetOrigin: "*"` | web test |
| P0.4 | Booting with a CSP that allows arbitrary scripts logs a warning naming the required policy | smoke test |

## 6. Open questions for review

1. Should `events()` also be exposed on the headless `FilmCraftBridge` (per-bridge stream), or is
   the page stream enough? Recommendation: yes, per-bridge, because automation hosts often hold a
   bridge rather than the visible editor.
2. Should `perf.snapshot` be push at 1 Hz or pull via `request("perf.stats")`? Recommendation: push
   while subscribed, because the gate and dashboards want a time series, not a poll loop.
3. Is a smaller postMessage method allowlist acceptable, or do hosts need the full surface?
   Recommendation: start small, expand on request with an audit.
