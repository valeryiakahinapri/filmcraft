# FilmCraft Rust/WASM toolchain and bridge

Use this skill when building FilmCraft for `wasm32-unknown-unknown`, changing the browser
JavaScript API, validating release size/performance, or packaging the static web app.

## Read the source of truth first

- [Web build, runtime, JS APIs, cloud PoC, and test instructions](../../../docs/web.md)
- [Web hosting and static-server requirements](../../../packaging/web/README.md)
- [CLI command and control-protocol docs](../../../docs/control-protocol.md)
- [Workspace layering and architecture](../../../docs/architecture.md)
- [Contributor/agent workflow](../../../docs/agents.md)

The committed Rust toolchain file, manifests, `xtask`, and those docs define current versions and
commands. Do not rely on toolchain paths, downloads, generated `target/` files, or running servers
from an earlier sandbox; install/activate the toolchain again in the current environment.

## Take upstream changes only as pinned release tags

When incorporating upstream (`storytold/filmcraft`) changes, merge the exact official release tag
(for example `v0.21.0`, whose annotated tag points at the release commit). Never merge or rebase
onto `upstream/main`'s tip, a nightly, or an arbitrary commit hash: a release tag is the only
upstream commit whose quality is known (it passed upstream's own release gate), while a random
tip may be mid-rebase, broken, or hours from being force-pushed away. If a specific unreleased
fix is genuinely needed, say so explicitly in the handoff and isolate it as a cherry-pick with
its own justification, rather than silently moving the base. Record which tag was merged in the
handoff notes so the provenance of the base is always answerable.

**Upstream rewrites history.** Do not `git merge upstream/main` and do not rebase the fork onto
it: a merge base that exists today can vanish. Take a release tag's *content* as a diff instead:
`git diff vPREV..vNEW | git apply --3way`, resolve, test, and record the tag. The full procedure,
the conflict hotspots against our cloud/host code and the per-tag runbook are in
[the upstream port plan](../../../docs/upstream-port-plan.md).

## Build and validate

1. Use the repository wrapper, not a separately invented web build:
   - `cargo xtask web --dev` for fast iteration.
   - `cargo xtask web` for the release distribution in `target/web/dist`.
   - `cargo xtask wasm` for the workspace's WASM compatibility check.
2. The wasm-bindgen CLI must match the crate version exactly. `cargo xtask web` checks this.
3. Keep the dev profile intact when comparing release output. Release optimization settings are
   separate; inspect `[profile.release]` and measure before changing either profile.
4. `cargo xtask web` runs `wasm-bindgen` first, then optionally `wasm-opt -O2` on the generated,
   bound `filmcraft_web_bg.wasm`. Do not optimize the raw Rust module before wasm-bindgen: that
   can remove metadata the binder needs. Binaryen is optional, so report whether it was used.
5. Test the actual generated WASM through
   `apps/filmcraft-web/tests/js-bridge.mjs`; a Rust compile alone does not validate JS glue,
   imports/exports, command behavior, or media bytes. Run the browser smoke test only when its
   required browser tooling is available. Report browser validation separately from Node tests.
6. Confirm the final package with the repository packaging script, archive validation, and an
   HTTP check that `.wasm` is served as `application/wasm`. Do not claim a server remains hosted
   across sandboxes; processes and ignored build output are ephemeral.

See [release-build and measurement workflow](kb/release-build-and-measurement.md) for profiling
and fair speed/size comparisons.

## Keep native and WASM capabilities correctly separated

- A browser build is single-threaded unless the build explicitly enables WASM atomics/threads and
  the deployment meets their requirements. Cross-origin isolation headers alone do not add
  atomics support.
- Do not enable a native Rayon/thread-pool feature globally when the implementation creates a
  worker pool that `wasm32-unknown-unknown` cannot support. Use a target-specific Cargo dependency
  feature to preserve native parallelism while omitting that feature on WASM; inspect the resolved
  feature graph for both targets after changing it.
- Browser exports and other long operations should use the existing bounded/cooperative job
  pumping path. Do not move work into a thread or silently substitute a success-shaped fallback.
- WASM code must not assume native filesystem paths, process IDs, system wall-clock APIs, thread
  sleep/spawn, or unrestricted memory. Follow the platform-specific helpers and limits documented
  in `docs/web.md`.

The native binary remains a separate target: the user's request is for a headless Linux CLI /
engine path, not a desktop GUI. Keep any native threading/performance work in the appropriate
native target and validate it independently.

## Audit the bridge against CLI behavior

`FilmCraftBridge` is an independent engine session; it is not the visible editor's session.
Use the shared engine command registry wherever possible, then audit CLI modes one by one:

1. Compare CLI commands, descriptions, JSON-Lines execution, inspection, import/probe/render/
   export, and job behavior against the bridge.
2. Expose browser-feasible operations with equivalent parameter validation and useful output;
   test that exports and reads return the expected bytes, not just a successful status.
3. Treat filesystem paths, directory discovery, process streams, native servers, and local-device
   access as host capabilities. Do not pretend these exist in the browser; provide a browser
   equivalent only where semantics are clear, and document unavoidable gaps.
4. Reuse shared probe/engine logic rather than maintaining subtly different CLI and web behavior.
   Exercise CLI and WASM outputs against the same fixtures/oracle where possible.
5. Bound input bytes, file counts, decode frames, allocations, recursion, and operation time.
   Invalid or unsupported input must reject/report an error; it must not crash or be reported as
   success.

See [bridge parity and browser capability boundaries](kb/bridge-parity.md) and the bridge section
of `docs/web.md` for the current API contract.

## Drive and serialize the visible editor

- `filmcraft.createBridge()` is an independent headless engine session. UI actions and layout
  snapshots must use the live page API (`window.filmcraft.request(...)` or its convenience
  methods), which dispatches through the UI control channel.
- For portable workspace layouts, wrap the existing docking model in a versioned JSON schema
  rather than inventing a second panel-tree format. Preserve ratio versus fixed sizing, active
  tabs, accordion/folded state and minimized groups; normalize viewport-relative floating-window
  rectangles; omit native-window/monitor placement and project-specific Timeline zoom/scroll.
- Parse and size-limit imported JSON, validate the entire layout before mutating UI state, and
  apply/save it as one operation. Keep transient apply separate from saving a named workspace's
  default, and document which panel-specific UI state the workspace file itself persists.

## Hosting and media storage

The shipped web distribution is static; cloud storage is a separate optional backend. Follow
`docs/web.md` and `packaging/web/README.md` for the current PoC contract. Keep that PoC loopback
only unless authentication, authorization, transport security, quotas, and storage isolation are
implemented and reviewed. Do not present it as a production SaaS service.

For browser proxy caching, key cached content by immutable source and proxy versions (for example
ETags/content hashes), not by filename alone. Revalidate versions before reuse, handle browser
storage quota/eviction, and make stale proxy invalidation explicit. A server-side transcode or
headless render is a separate service feature; do not imply the static web package provides one.

The SaaS gap analysis (33 gaps, four phases) lives in
[docs/web-saas-gap-analysis.md](../../../docs/web-saas-gap-analysis.md); the program-level plan is
`.agents/PLAN.md` §7. Read the gap analysis before proposing a cloud or workspace feature: the
triage says what is already decided, what is deliberately deferred (wasm threads, browser HEVC
encode, detached panels, native mobile apps), and which decisions still need an ADR.

## Surveying upstream and forks without cloning the world

Two durable methods from the December 2026 survey:

- **Upstream**: a bare single-branch clone (`git clone --bare --single-branch --branch main`) is
  ~65 MB and makes `git rev-list` / `git diff --stat` exact. The GitHub compare API caps at 250
  commits and 300 files, and the commits API can skip commits that share a timestamp, so never
  trust its counts for a decision; use the clone for numbers and the API for PR titles
  (`/search/issues` with `repo:… is:pr is:merged merged:LO..HI`, max 1,000 per window).
- **Forks**: repository search needs `fork:true` (forks are otherwise invisible) and supports
  `pushed:>YYYY-MM-DD`. Sort by stars for quality, by `updated` for activity; inspect candidates
  with the compare API (`/repos/storytold/filmcraft/compare/main...owner:branch`). Expect
  packaging, not product code — see [the fork survey](../../../docs/fork-survey.md).

Raw counts, theme shares and the reusable patterns are in
[`kb-upstream-fork-survey.md`](../../kb-upstream-fork-survey.md).

## Asset and clean-room constraints

Follow `AGENTS.md`: do not copy PhotoCraft implementation or artwork; use FilmCraft's own theme
tokens and original assets. New assets require an approved license, sidecar, and attribution
entry. Preserve the Rust safety rules, bounded hostile-input handling, layering, and `cargo xtask
ci` gates.
