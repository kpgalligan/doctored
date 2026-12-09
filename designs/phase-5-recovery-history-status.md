# Phase 5 — native recovery and history (ADR)

- **Status:** Accepted — open items remain ([#11](https://github.com/kpgalligan/doctored/issues/11))
- **Phase / dates:** Phase 5 (5A–5D) of the [implementation plan](professional-photo-editor-implementation-plan.md), 2026-09-09 (layer-comp note added 2026-09-19)
- **Original:** [archive/phase-5-recovery-history-status.md](../archive/phase-5-recovery-history-status.md) — full history, measurements, receipts
- **Key commits:** `83de68c` (Phase 5 with Phase 6 selection work), `5adcb8d` (12D-1 layer comps note); Phase 4 was `968e0ee`

## Context
Phase 1 found no verified recovery: `autosavesInPlace = false`, `autosavingDelay` defaulting to zero and an
inherited autosave file type that would write the imported format (e.g. JPEG) through saved-marker logic.
Undo was a fixed 24 levels with no visible history. Phase 5 built native recovery for dirty native, imported
and untitled documents, an enumerable memory-budgeted history, and named snapshots, sharing one host archive.

## Decisions
- **Own the autosave path.** `ImageDocument` disables inherited draft/in-place autosave
  (`autosavesInPlace`/`autosavesDrafts` return false, `app/Sources/ImageDocument.swift`) and routes explicit
  AppKit autosave requests and scheduling through `app/Sources/RecoveryCoordinator.swift`. *Why:* inherited
  autosave could write an imported type and mark it saved.
- **Recovery store** in `~/Library/Application Support/Doctored/Recovery` (tests: `DR_RECOVERY_DIR` and a
  private preference domain). A checkpoint is due **30 s** after an uncheckpointed committed change, polled on a
  **0.5 s** tick (`DR_RECOVERY_INTERVAL_SECONDS` overrides, clamped 1…3600); gestures, Action replay and the
  busy worker defer capture — a scheduling interval, not a durability deadline.
- **Two atomic generations** (`app/Sources/RecoveryStore.swift`): the worker receives captured values only,
  writes a complete generation, then atomically replaces a small manifest; current and previous generations
  are kept, and a damaged current image/selection/snapshot list falls back to the previous with a warning.
  Publication is ordered for power loss: `fsync` the
  staged tree, move it to its generation folder, write `.manifest-<UUID>`, barrier-flush the recovery directory,
  `rename` it over `manifest.json` (the only step under the publication gate's lock), then fully flush the
  directory (a first checkpoint also flushes the recovery root and its parent). Cleanup removes stray
  `.staging-`/`.manifest-`/`.rebuild-` entries. Since 13C-3 each state is a tile-pool skeleton beside one
  `<recovery>/pool` per record, whose payloads are durable before the skeleton is published and which is
  collected after the cleanup ([phase-13c-incremental-io-status.md](phase-13c-incremental-io-status.md)).
  File leases (`RecoveryLease`) stop another live instance from claiming an open document's copy; forced
  termination releases the OS lease. Unreadable entries are reported individually, never hiding readable ones.
- **Recovery opens a dirty untitled native copy.** The recorded source path is informational, including when
  the source moved; imported JPEG/RAW originals are never overwritten. A confirmed preserving save removes
  recovery only when the image is clean and the session snapshot list is empty; saving an older captured
  revision keeps newer work; a normal close discards recovery and blocks a late worker publication.
- **Discard All** (Recover Unsaved Work ▸ Discard All…, MCP discard_recovery all): one confirmation, then every
  listed copy; a copy an open document claimed since listing, or one that cannot be removed, is left and counted
  in the status line (named in the MCP reply).
- **Recover Unsaved Work window** (`app/Sources/RecoveryWindowController.swift`): opens by itself only at launch
  (abandoned copies or a discovery error). A failed checkpoint never opens it; the editor's status bar shows
  "Recovery off", whose click opens it. It opens with the newest copy chosen; Recover Copy is the default button
  and a double-click recovers; a recover that empties the list closes it unless the copy came back with a
  warning. Its status line says undo history is not kept, also beside the off-notices.
- **A reopen refusal names its largest part** (`RecoveryCapacity.validate`): the current state's layers, the
  session snapshots, or the larger stage (decoding the copy or drawing the reopened document), with its size, and
  gives recovery's own remedy — save the snapshots as `.drsnapshot` files and remove them, or merge or flatten
  layers, reduce the image size, or (high depth) lower its depth. Not the shared job remedy ("a smaller image or
  region"), which does not fit a small layered document.
- **Shared host archive** (`app/Sources/EditingStateArchive.swift`) wraps an unchanged native `.doctored` image plus
  selection, layer targeting and export settings; its schema is independent of DRDC (v1 then; now v4, adding
  typed/float storage and the linear-light tag). Names, geometry, indices, targets, versions and metadata sizes
  are validated before applying; selection materializability is checked on decode so corrupt coverage cannot
  bypass the previous-generation fallback.
- **History model.** `EditingState` (`app/Sources/EditingState.swift`) is one full immutable state: document,
  current/previous selection, Quick Mask mode, layer selection, paint target, export settings; saved-file
  identity stays on `ImageDocument`. `DocumentHistory` owns the enumerable timeline; `NSUndoManager` keeps
  transition IDs and grouping (`levelsOfUndo = 0`). A new edit after navigation drops the redo branch.
  Window > History and MCP `list_history` / `restore_history` / `set_history_budget` expose it.
- **History budget** = working limit / 4 (`DocumentHistory.budgetBytes`), counting unique core allocations once plus
  deduplicated selection arrays and display/contour estimates; oldest transitions are evicted, but the nearest
  reversible transition always survives (disclosed in panel and report). A separate **4096-transition cap**
  bounds bookkeeping.
- **Named snapshots** (`app/Sources/NamedSnapshots.swift`): at most **32** per session with budget
  working limit / 4 (`NamedSnapshots`); captures over budget are refused; restoring a different state is one undoable
  action, restoring the current one a no-op. Save/Load Snapshot writes/reads portable `.drsnapshot` packages.
  Ordinary `.doctored` saves embed neither the session list, the transient selection nor history. Session snapshots
  force recovery even for a clean image and expire on normal close.
- **Deliberate limits:** a transient selection alone on a clean image does not trigger recovery; history and
  snapshot management are not recordable Action steps; history is session-only (no persistent branches or
  unlimited revisions); snapshots are full states, distinct from layer comps (12D-1 `core/src/doc_comps.rs`
  restores an arrangement without pixels, selection or history).

## Rejected alternatives
- Enabling inherited `NSDocument` autosave — writes the source type and passes through saved-marker logic.
- Treating `NSUndoManager` as the history list — it is not enumerable; it only groups/navigates transitions.
- Fixed step count — a byte budget with a nearest-step exception tracks real cost.

## Consequences
- New editing state that must survive a crash belongs in `EditingState` and the archive (bump its version).
- Recovery/snapshot writes are subject to working-memory admission and can refuse; native files do not
  preserve in-memory sharing between snapshots, so a large snapshot list may be refused though cheap in session.
- Tests: `scripts/verify_phase5.py` (MCP, forced restart; `--suite discard-all`),
  `scripts/history-probe/` (AppKit lifecycle), `scripts/phase5_{history,recovery,snapshots}.py`.

## Open items (verified 2026-09-26)
- `DONE` — Power-loss durability: the manifest publication is ordered and
  flushed ("Two atomic generations" above); see also [phase-1-integrity-status.md](phase-1-integrity-status.md).
- `DONE` — `verify_phase5.py --suite recovery` and `--suite snapshots` follow
  the current formats: typed layer rows (`mask`, group kinds) and the archive version `EditingStateArchive.swift` declares.
- `DONE` — the capped-history edit's O(n) term: `DocumentHistory`
  evicts its oldest entry by clearing the slot and advancing a head offset (compacting once the dead prefix reaches
  the live count) instead of `removeFirst()`, so the evicted state is released at once and nothing shifts. Medians
  of three runs each (jobs-probe "history bookkeeping cost", -Onone), 50 → 2000 entries: before, `cap_edit_ms`
  0.163 → 0.392 and `cap_drop_ms` 0.003 → 0.113 (growth 0.229 / 0.110, remainder 0.119 ms); after, 0.151 → 0.307
  and 0.003 → 0.115 (growth 0.156 / 0.112, remainder 0.044 ms, inside the 0.05 ms bar). Per run the remainder
  varies: 0.025 / 0.198 / 0.137 ms before, 0.027 / 0.049 / 0.043 ms after — every after run clears the bar, which is
  the evidence for `DONE` (one before run did too, so the medians overstate the contrast). What remains is
  `dropHistoryUndo`'s NSUndoManager walk, AppKit's residual (`levelsOfUndo` stays 0).
- `OPEN` [#11](https://github.com/kpgalligan/doctored/issues/11) — Snapshot package compression and dedupe (13C-4, waiting
  on the owner's D4); recovery's shipped as 13C-3, in [phase-13c-incremental-io-status.md](phase-13c-incremental-io-status.md).
- `DONE` — Tiled undo backing: per-edit history bytes measured with tiles (13B-5, 2026-11-15); the history
  budget (working limit / 4, 4096 transitions) and the 32-snapshot cap kept, the record in
  [phase-13b-tiled.md](phase-13b-tiled.md#13b-5-contract).
- `OPEN` [#11](https://github.com/kpgalligan/doctored/issues/11) — Broader history/snapshot workloads at 24/48 MP.
- `DONE` — Selective layer comps — 12D-1 (`core/src/doc_comps.rs`, Window > Layer Comps…).
- `DONE` — Recovery of embedded assets and high-depth buffers (plan §5 boundary) — Phase 8 retained sources, camera
  RAW layers only since the 2026-10-10 removal
  (`archive/phase-8-retained-source-status.md`, "Native save, portable snapshots and recovery retain assets")
  and typed/float archive storage (`EditingStateArchive` v2–v4).
- `DONE` — Optimized Swift unqualified (Release `make app`, qualified from Phase 7E on).
- `DROPPED` — Persistent branch history and unlimited revisions: declared out of scope (plan §5 boundary).
