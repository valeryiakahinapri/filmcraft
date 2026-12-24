# Local media access: folder cache, asset identity and revisions

*Status: **proposed**, 2026-12-25, written after a code review of the web storage stack
(`fs.rs`, `opfs.rs`, `import.rs`, `cloud.rs`, `storage.rs`, `recovery.rs`) and
browser-capability research, then peer-reviewed by a fresh-context agent; every verified finding
from that review is folded in below. This is a design, not an implementation; the work items it
produces live in [`.agents/PLAN.md`](../.agents/PLAN.md) §8.*

## 1. The question

The user asked: does a *local folder access mode* (the app asks for a cache folder once) make
sense, or is OPFS/browser local storage enough? The driver is full-resolution work — scrubbing
against local files instead of 480p proxies or network streams. And the complication: file
management and sync with a local folder is messy — the same visible name (`xxxx.mp4`) might have
been updated in the cloud.

## 2. The backend model this design must fit (user-provided context)

The product's cloud backend treats media as **immutable objects under revision stacks**:

- An uploaded mp4 is one version, full stop — uploads are never edited in place.
- Generated media (from the generative model providers) is one asset **per take**; a re-roll is a
  new asset, not a mutation.
- Every edit the editor makes is **non-destructive and applied at runtime** on top of the raw
  footage; there is no baked intermediate.
- If an edit chain ever runs too deep to apply at runtime, the caching/baking decision belongs to
  the rest of the cloud backend, mostly outside FilmCraft.

That model answers the "same name updated" problem before it is asked: **there is no such thing as
an updated `xxxx.mp4`** — there is only a new revision of an asset, and the old revision keeps its
identity forever. A cache keyed by revision can never be stale-by-name.

## 3. What each storage tier is for

| Tier | Today | Right role | Limits |
|---|---|---|---|
| In-page `File` handles | picks and drops, read by reference | The *user's* files this session; never copied | Gone when the tab closes |
| In-memory chunk cache | 384 MiB LRU of 1 MiB chunks (`fs.rs`) | Decouple demuxer reads from fetch latency | RAM, per-session |
| OPFS | recovery snapshot, media copies (≤4 GiB), proxies | The **default cache**: zero-permission, every evergreen browser | Per-origin quota; invisible to the user; wiped if the browser decides |
| URL streaming | cloud sources over HTTP `Range` | Anything that should not be downloaded whole | Network latency on random scrub |
| **User directory cache (new)** | — | The **power-user cache**: no quota, user-visible, survives browser clears | Chromium-only picker; permission lifecycle; multi-profile care |

## 4. Option analysis

**A. OPFS only (status quo, improved).** Zero new permission UX, works on Firefox/Safari. The
wall: quota. A 4K project with an hour of originals is tens of GB; OPFS gives a browser-managed
ceiling that shrinks under pressure, and `navigator.storage.estimate()` is advisory. Streaming
mode exists precisely because OPFS cannot be trusted with whole originals.

**B. User directory as the only cache.** No quota, durable, user-manageable. Cost: the picker
(`showDirectoryPicker`) is **Chromium-only** (Chrome/Edge/Opera; Firefox and Safari ship OPFS but
no pickers — verified against MDN and current support articles), the permission lifecycle is real
(§6), and making it the only cache would lock Firefox/Safari users out of caching entirely.

**C. Hybrid — OPFS default, directory opt-in (recommended).** OPFS stays the always-there cache
for proxies, recovery and small originals. A user-chosen directory (Preferences ▸ Media ▸ Local
media cache) becomes the preferred tier when set: proxies and originals go there, OPFS holds only
recovery and overflow. Users who work with full-resolution media opt in once; everyone else is
unaffected.

**D. No cache, streaming only.** Simplest, and random scrub over HTTP `Range` at full res is
exactly the latency being complained about. Rejected as the primary mode; stays as the fallback.

**The full-res scrub claim, stated precisely.** Decode dominates **only when a current proxy
exists** (2.35 ms/frame at 480p vs 10.5 ms at 1080p, 4.5×). When the proxy is missing or stale
(the PoC does no transcoding; a proxy is only "current" while its `sourceEtag` matches), a scrub
runs against the source at full res and every chunk miss is an HTTP round trip. So the directory
tier wins scrub exactly when **the proxy is absent or Range latency exceeds decode** — on loopback
the 384 MiB chunk cache already hides much of that, on real CDN links it does not. The tier's
reliable wins are: the original is *there* (pause, export, review — no re-download, no mid-session
eviction), no quota ceiling, survives browser clears, and offline work. The scrub UX stays
proxy-first either way; full res on release/pause is then served from disk.

## 5. Asset identity — the design that removes the sync mess

**Content addressing, not names.** Every blob in every cache tier is stored under its own hash:

```text
<cache root>/                              OPFS root, or the user-chosen directory
  media/<sha[0..2]>/<sha256>.<ext>         originals and proxies alike, deduped
  manifest.json                           portable shadow of the index (hashed ids only)
```

**Ownership lives in a side-table, not in the folder.** An authoritative index in IndexedDB maps
every cached blob to what it is:

```text
blobs:  sha256 -> { size, first_seen }
assets: (workspace_id, asset_id, revision) -> { sha256, display_name, source: cloud|local|generated }
uses:   sha256 -> { last_use, projects[] }
aliases: old_virtual_path -> sha256          (migration; see §7)
```

This split resolves the three problems a pure `(asset_id, revision)` path layout cannot:

1. **Tenancy and purge** — `workspace_id` is a first-class field, so a per-workspace purge and a
   GDPR deletion can find every blob a tenant owns (the architecture doc's `ws/{id}/` prefix
   exists for server-side authorization; the client cache mirrors it in the side-table, not in the
   file layout).
2. **Dedup** — identical bytes under different asset ids (or shared across workspaces) are one
   blob; refcounting is the `assets` rows pointing at it.
3. **Migration** — renaming the existing OPFS media copies is not required at all; an alias row
   points each old virtual path at the blob once it is first read (lazy, §7).

Rules:

- **Immutable blobs.** A revision is written once and never mutated. "The same mp4 was updated in
  the cloud" is structurally impossible — an update is a new revision with a new hash, a new path.
- **The folder's manifest is a portable shadow, not the live index.** It contains hashed ids and
  sizes only (no workspace ids, no activity timestamps — a shared machine must not be able to
  read a user's usage patterns out of it), and is flushed **throttled** (on close, or every few
  minutes), never on every access — a synced folder (Dropbox/OneDrive/SMB) would otherwise
  churn continuously. The live LRU index stays in IndexedDB.
- **Verification ladder**: `size + mtime` on every open; SHA-256 on first write and on demand; a
  mismatch evicts the blob and refetches. A user deleting files out from under the app degrades to
  a re-download — *provided* the app knows where to refetch from, which is what the provenance
  rows are for (§7 item 4).
- **The cache is a cache.** No conflict resolution, no merge, no sync: the cloud's asset + revision
  metadata is authoritative. "Do I have revision R of A?" is a side-table lookup, not a folder
  scan.
- **Never manage what we did not create.** In the user-directory tier the app creates exactly one
  subfolder (default "FilmCraft Media Cache") and only reads/writes/deletes inside it.

## 6. Permission and lifecycle UX

- **Ask once per origin+browser profile, not per project.** The handle is stored in IndexedDB
  (handles are structured-cloneable) and, on later launches, checked with `queryPermission`
  (silent). When the grant has lapsed — Chromium lapses directory grants for non-installed
  origins — the tier shows **"re-grant"** in Preferences with a button (the re-request itself needs
  user activation; there is no silent re-ask). A lapsed grant is a *normal state*, surfaced, not
  an error.
- **Scope is the workspace**, in the side-table (one folder, one namespace, blob-deduped).
- **The tier does not exist in cross-origin iframes**: `showDirectoryPicker` requires top-level
  user activation and a permissions policy. Embedded deployments (the SaaS's host-integration
  case) get OPFS only; the Preferences ladder says so instead of hiding the option.
- **Degradation ladder**, each state with its reason: `directory (set)` → `directory (grant
  lapsed — re-grant)` → `OPFS` → `streaming`, all reported by `filmcraft.storage.info()`.
- **Multi-tab and multi-profile**: *reads* are unlocked — any tab may read any blob (immutable
  files need no serialization). Only *writes and evictions* take the Web Lock (G31), with a
  `BroadcastChannel` invalidation so other tabs drop their handles on an evicted blob. Web Locks
  are per browser profile, so **two profiles pointed at the same folder are unsupported**: the
  manifest detects a foreign write (its generation counter changed under us) and rebuilds itself
  from a scan with a one-time warning.
- **Mid-session revocation**: a failed permission check demotes to OPFS for the session and says
  so on the status bar; the handle is kept for the next launch.

## 7. What this changes in the code (work items, not this round)

1. `local_cache.rs` (new module, no upstream-owned files — Lane 0 modularity): backend trait
   `Put/Get/Evict/Manifest`, OPFS implementation first, directory implementation behind a pref;
   the side-table lives beside it in IndexedDB.
2. **Migration without re-keying**: on first run, scan the existing OPFS `media/`, `proxies/`,
   `cloud-proxies/` as-is and write alias rows (old virtual path → sha256, computed lazily on
   first read). `recovery.rs::restore_media` keeps registering by the old names; the alias layer
   resolves them. Nothing is renamed, hashed in bulk, or broken on the first run after upgrade.
3. **Provenance for every entry**: `fs.rs` entries gain an optional `(workspace, asset, revision)`
   provenance record (cloud imports already call `record_media`; local picks get synthetic ids —
   `local-<sha256>`), so a read failure (blob evicted or deleted) can transparently refetch when
   a source exists, instead of surfacing a hard read error. Today only cloud render-map entries
   have provenance.
4. **Eviction**: a user-set cap per tier (default: none for the directory, OPFS keeps today's
   quota-driven rules), a startup sweep, **per-asset `last_use = max(blob last_use)`** (per-blob
   LRU would evict originals before proxies — the opposite of the tier's purpose), and blobs
   referenced by open projects are pinned. `importAsset {mode:"auto"}`'s capacity check routes
   through the *active* tier, not OPFS alone.
5. **Streaming writes**: prefetches stream into the directory tier through
   `FileSystemWritableFileStream` (`createWritable`), never `response.blob()` — today an 8 GiB
   source passes entirely through memory before `store_blob`. The whole-file SHA-256 computed
   during an upload session (G32) is *reused* as the revision hash — the cache never hashes twice.
6. `storage.info()` reports both tiers (OPFS from `navigator.storage.estimate()`, the directory
   from the side-table), the active tier, and the ladder state.
7. The browser gate gains a directory-tier smoke test (Chromium only): pick a temp folder, import,
   close, re-open, verify no re-download; a second run that deletes a file verifies refetch.
8. `docs/web.md` storage section rewritten around the tier ladder.

## 8. What we are explicitly not doing

- **No baked edit-chain cache** in this cache. If a deep non-destructive chain ever needs
  materializing, it is a *render cache* keyed by the edit-stack hash — a separate design that
  belongs mostly to the cloud backend (user's context); the frame server's draft/scrub-preview
  keys already cover the in-editor cases.
- **No sync of projects into the user directory**; the folder holds media blobs only. "My project
  in my folder" is the package download (G12), not background sync.
- **No per-file user renames in the cache**; names are identity. Display names live in the
  project and the cloud metadata.
- **No support for two browser profiles sharing one folder** (detected, warned, rebuilt).

## 9. Decision summary

| Question | Answer |
|---|---|
| Local folder mode? | Yes, as **opt-in tier C (hybrid)**: OPFS default, user directory for full-res work |
| Ask once or per project? | Once per origin+profile; workspace-scoped in the side-table; handle persisted in IndexedDB; lapsed grants get a visible re-grant button |
| Is OPFS enough? | For proxies and recovery, yes. For originals of real projects, no (quota) — hence the directory tier |
| Unique file names / UUID? | Yes: blobs are content-addressed by SHA-256; `(workspace, asset_id, revision)` lives in an IndexedDB side-table |
| Same name updated in cloud? | Cannot happen: updates are new revisions → new blobs; old blobs stay until evicted |
| Sync complications? | None: the cache is a pure read-through cache keyed by immutable content; the side-table is rebuilt from a scan when lost |

## 10. Open questions

1. Should the directory tier also hold *rendered exports* the user downloads (a "renders"
   subfolder), so re-downloading an export is local? Lean yes, small.
2. On OPFS quota pressure, spill into the directory tier (copy-on-evict) or just drop? Lean drop:
   copying multiplies disk use for little gain.
3. Two workspaces sharing one machine: dedup says one folder; privacy says per-workspace folders a
   user can wipe. Lean one folder + side-table purge.
4. Should a slow or synced folder (network drive, Dropbox) be detected and warned about? Lean yes:
   a cheap latency probe on selection plus a warning that the tier's speed claims do not apply.
