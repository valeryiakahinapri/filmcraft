# FilmCraft session handoff

This note records the seam between the completed perf/header round and a fresh sandbox. It is not
the project roadmap; derive the next work from the user's latest request and [PLAN.md](PLAN.md),
which tracks the user's seven layout items to landed/deferred status and specs the deferred ones.

## Published state

- `origin/main` (the fork) carries this round as two commits on top of the clipboard/storage
  round: the upstream **v0.21.1 release hotfix** applied as content (zero conflicts on the correct
  base; see PLAN.md §1), then the scrub/playback performance pass and the header/persistence
  round (PLAN.md §3 and §4).
- The deployed wasm preview still runs the previous build: **the bundle was not rebuilt this
  round** (the sandbox's disk filled during native test validation). PLAN.md §5.J is the rebuild
  + gate worklist.
- The browser gate scripts were never committed to the repo and were lost with a sandbox
  recycle — commit them when rebuilt (PLAN.md §5.I).

## Quality gates that ran on this branch

- `cargo test -p filmcraft-ui-egui --lib`: 417 passed (native).
- `cargo test -p filmcraft-engine --lib file_tests`: 8 passed (incl. both v0.21.1 tests).
- `cargo test -p filmcraft-web`: 27 passed.
- `cargo check` for wasm32 of ui-egui + web: clean, three times across the round.
- The kittest integration suite (`tests/it`) did **not** run here — the 9.9 GB rootfs filled at
  99 % mid-build. The two adapted integration files (`sequence_tabs_ui.rs`,
  `shared_docking_ui.rs`) were reviewed against the new behaviour instead; a session with disk
  headroom must run them before touching the dock further.

## Lessons this sandbox taught

1. The sandbox can recycle back to an earlier snapshot mid-round: toolchain installs, fetched
   refs, PLAN.md and uncommitted work were all lost once. The toolchain now lives under
   `/home/z/my-project/tools` (`RUSTUP_HOME`/`CARGO_HOME` exports), and PLAN/HANDOFF are committed
   with the round, so a recycle loses nothing durable.
2. The parent agent's Bash/Read/Write tools failed for long stretches; sub-agents' shells kept
   working — every substantial step of this round ran through them. When it recurs: probe
   cheaply, delegate the work, verify with read-only agents.
3. A 9.9 GB rootfs cannot hold the full native test build plus a second integration suite:
   `target/debug/incremental` (up to 841 MB) and the re-extractable `registry/src` are the safe
   frees; `cargo test -p filmcraft-ui-egui --lib` fits only with `CARGO_INCREMENTAL=0` and
   staged invocations. Never delete `target/release` mid-build (a previous session paid a full
   recompile for it).

## Immediate seam for the next session

1. PLAN.md §5 is the worklist, in the user's own numbering: the right rail (C), panel sizing
   (E), auto-Vertical (F), the narrow-window reflow (G), the test harness (I), then the wasm
   rebuild + browser gate (J).
2. Before any dock work: run the kittest integration suite once on a machine with disk, to green
   the two adapted test files.
3. The upstream cherry-pick candidates (ui.drag pointer holds, caption scrub grabs, live audio
   mixing off the render pool) are listed in PLAN.md §1 — evaluate them individually if the scrub
   work continues.
