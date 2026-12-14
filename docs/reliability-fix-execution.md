# Reliability fix execution evidence

## Scope and safety

All repository edits and renderer outputs are in the isolated copy `/Users/huangshawn/.hermes/cache/scratch/cc-switch-reliability-fix`. No source changes were made to the original repository. Rust builds intentionally reuse the approved `CARGO_TARGET_DIR=/Users/huangshawn/Downloads/代码/cc-switch-project/cc-switch/src-tauri/target`. Evidence is retained in `/Users/huangshawn/.hermes/cache/scratch/cc-switch-fix-evidence`; no caches or backups were cleared. No other agents were started. Tests use isolated test homes, in-memory SQLite, and loopback HTTP fixtures; no user clients were launched and no production credentials or real upstream requests were used. Changes remain uncommitted.

**No real DMG installation, signed application, or real client task was tested.** Automated success does not establish those release-level claims.

## Changes already present before independent review

The inherited uncommitted work fixes interrupted first activation recovery, ordinary-provider switching during workspace mutations, bounded unused connection history/projection retention, workspace deep-link listener registration, checked-empty model rejection, browser storage failure handling, and first-activation recovery button eligibility.

Existing phase evidence remains available:

- `backend-red.log` / `backend-green.log`: first interrupted activation restore failed, then passed.
- `concurrency-red.log` / `concurrency-green.log`: ordinary switch must fail fast with conflict during an in-flight workspace mutation.
- `retention-red.log` / `workspace-green.log`: unused history must remain bounded.
- `frontend-red-valid.log` / `frontend-green.log`: checked-empty models and storage failures (3 behavior failures, then 3 passes).
- `deeplink-red.log`: default workspace startup did not mount import listener; current complete unit suite covers `WorkspaceDeepLink.test.tsx`.
- `restore-button-red.log`: interrupted-first recovery action was disabled; current complete unit suite covers that action.

These are distinct from the four additional review findings below.

## Four independent-review blockers repaired

### 1. Atomic projection reclamation

`compact` only computes a deletion list and compacts an in-memory document. `save` serializes the document, then executes all provider deletions and the document upsert in **one SQLite transaction**. Any delete, upsert, or commit error aborts the transaction. The regression installs a real `BEFORE INSERT` SQLite trigger with `RAISE(ABORT, ...)`, verifies that save fails, compares the exact old setting, and directly checks the raw provider row still exists. This is actual database rollback evidence, not a mocked result.

### 2. Per-client recovery does not hide other pending clients

Recovery removes only the current app's backup. It updates that app's activation item to `RESTORED`, and keeps the original run and journal `needs_recovery` while any uncommitted backup for that operation remains. Only the last pending client permits `completed`. The multi-client regression performs real Claude/Codex activation using loopback fixtures and real owned files/backups, models interrupted commit markers, restores Claude, verifies Codex remains `needs_repair` and the operation remains pending, then restores Codex and verifies completion.

The test does not claim two simultaneously interrupted network requests occurred: it explicitly models a durable multi-backup interruption by resetting commit markers on **real activation-produced** backups/snapshots. Separate inherited interrupted-first testing actually aborts an in-flight activation.

### 3. Recovery target CAS

`ClientStatus.restoreOperationId` is an optional serde-default field for old persisted documents. Status computes the authoritative target: newest eligible uncommitted recovery first, otherwise newest committed backup. The TypeScript API and Tauri command accept `expectedOperationId`; the UI sends the returned target and applied revision. Revision and exact operation comparison, plus snapshot selection, happen while activation/config/document locks are held, before any owned bytes or takeover state are touched.

Missing targets fail closed, including the legacy revision-only API. This intentionally avoids guessing even for committed backups: a same-revision model change cannot be distinguished by revision alone. Existing caller shape remains accepted but returns conflict rather than silently restoring a different operation. Pending recovery also checks revision (null first-activation revision uses explicit zero). Regressions cover missing target, wrong target with unchanged file bytes, exact target success, and a real same-revision second activation rejecting the old committed target without changing file bytes/current provider.

### 4. Deterministic bounded operation expiry (no permanent Bloom)

The workspace document stores a scalar `operation_epoch`; status returns `operationEpoch`. New frontend IDs are `workspace-<epoch>-<crypto.randomUUID()>`. Backend checks an existing journal **first** to retain old-operation idempotency/payload-conflict behavior. Unknown IDs are accepted only when they carry the exact current epoch. Every journal retirement atomically advances the scalar generation with the document save. Therefore a retired ID cannot ever re-enter the valid namespace. Unknown old-epoch IDs are deliberately rejected too: clients must refresh status and create a fresh ID. There are no false-positive Bloom collisions or ever-growing retired-ID arrays. Counter overflow fails closed.

Retention is 128 recent audit operations **plus live/recovery references**; active ownership records are not sacrificed merely to satisfy an arbitrary audit bound. Old connection revisions remain while live/current/failover/recovery references require them.

Legacy documents containing `expired_operations` are loaded into the next epoch so their unknown old namespace is rejected. Retained journal IDs remain queryable; the next successful save removes the obsolete field. Repeated reads produce the same migration epoch, and it is persisted once. Tests cover compacted document shape, generation stability without a new retirement, legacy migration, old retired/never-executed IDs rejected, retained exact result replay, and new-epoch activation success.

## RED / GREEN evidence and fixture approvals

Parent explicitly approved adding regressions and adapting API fixtures/mocks while retaining existing behavior assertions. The review regressions were added **before production fixes**:

```
cd <isolated-copy>/src-tauri
CARGO_TARGET_DIR=<approved-target> cargo test --lib review_
```

`review-four-red.log` records exit 101, **0 passed / 4 failed**, each at its intended behavior:

1. provider deletion did not roll back when document save failed;
2. permanent probabilistic tombstones remained;
3. revision-only pending restore guessed the target;
4. restoring one app incorrectly completed an operation with another pending backup.

`review-red.log` also preserves the initial two database/expiry failures. Subsequent full-suite GREEN includes all four plus boundary regressions; additional boundary tests are not mislabeled as pre-fix RED.

Approved fixture adaptations and their reasons:

- Rust activation IDs and matching expected projection IDs now carry epoch zero. IDs are explicit fixture inputs required by the deterministic protocol, not relaxed success expectations. Existing success, file byte equality, preservation, current-provider, and payload-conflict assertions remain.
- Restore fixtures now obtain the exact backend status target instead of calling the unsafe revision-only restore. External-edit conflict assertions remain unchanged.
- Frontend status mocks include required `operationEpoch`; restore fixtures include `restoreOperationId`, and expected invocation assertions retain app/revision checks while adding the exact operation argument.
- The rollback regression uses a raw SQL row count rather than provider resolution: its intentionally reclaimable fixture has no resolvable connection, and resolution produced an unrelated configuration error after rollback succeeded. The provider-preservation assertion is still exact (`count == 1`), not weakened.
- Newly added same-revision/epoch boundary tests initially assumed a historical stack of restore backups. Production intentionally keeps the latest committed backup only. Their cleanup expectations were corrected to the actual one-step restore contract; stale-target rejection, unchanged bytes/current provider, retained-id replay, fresh activation, and exact restored first-model bytes remain asserted. Those first boundary failures are retained in `review-cargo-tests-final.log` and are not counted as original blocker RED.
- An overly broad temporary fixture-ID replacement was corrected before verification; final diff preserves existing identifier/model semantics except required operation/projection IDs.

Intermediate compile/typecheck/mock failures are retained: `review-green.log`, `review-green-2.log`, `review-typecheck-initial.log`, `review-typecheck.log`, `review-unit.log`. Initial strict Clippy found the legacy wrapper unused; the Tauri missing-target branch now explicitly uses that fail-closed wrapper (`review-clippy.log` records the initial error).

## Final real verification

All commands below completed with **exit 0**. Full output remains in the evidence directory.

| Command | Final log | Result |
| --- | --- | --- |
| `pnpm typecheck` | `review-typecheck-verified.log` | Pass |
| `pnpm test:unit` | `review-unit-verified.log` | 84 files, 525 tests passed |
| `pnpm format:check` | `review-format-verified.log` | Pass |
| `pnpm build:renderer` | `review-build-verified.log` | Vite production renderer built |
| `node --test scripts/check-trim-contract.test.mjs` | `review-contract-tests-verified.log` | 13 passed, 0 failed |
| `node scripts/check-trim-contract.mjs` | `review-contract-verified.log` | PASS: 189 files, 141 handlers, 137 invokes, 853 locale keys |
| `cargo fmt --check` | `review-fmt-delivery.log` | Pass |
| `cargo clippy --all-targets -- -D warnings` | `review-clippy-delivery.log` | Pass, strict warnings-as-errors |
| `cargo test --tests` | `review-cargo-tests-delivery.log` | Full unit/integration pass |

Rust commands use the approved target directory. The final Rust log has 1966 library passes plus integration suites (2073 passes across 13 test binaries, zero failures). Two pre-existing opt-in database performance diagnostics remain ignored: `perf_backup_export_import_paths`, `perf_import_phases`; they were not removed or reclassified. Earlier full-success evidence is also retained in `review-cargo-tests-verified.log`.

Non-blocking output: Node experimental localStorage warnings, intentional error-boundary fixture stderr, and Vite large-chunk advice. The strict Clippy run is clean. No claim of warning-free frontend output is made.

## Modified / added files

Review-specific production changes:

- `src-tauri/src/services/workspace.rs`: transactional reclaim, per-client completion, target CAS/status, scalar expiry/migration.
- `src-tauri/src/commands/workspace.rs`: optional restore target forwarding and fail-closed legacy branch.
- `src/lib/api/workspace.ts`: operation epoch/status target and restore parameter.
- `src/components/workspace/BusinessWorkspace.tsx`: epoch UUIDs and explicit restore target (also contains inherited UI reliability changes).

Review tests / fixtures:

- `src-tauri/src/services/workspace_review_tests.rs` (new): SQL failure injection, compacted shape/generation, legacy migration.
- `src-tauri/src/services/workspace_activation_tests.rs`: multi-client/target/epoch boundary regressions and approved fixture API adaptations.
- `src-tauri/src/services/workspace_regression.rs`: epoch-compatible retired-operation fixtures (also inherited retention regressions).
- `tests/components/BusinessWorkspace.test.tsx`: approved status/restore mock adaptation.
- `tests/components/WorkspaceReliability.test.tsx`: target and epoch assertions (new in inherited phase).
- `docs/reliability-fix-execution.md` (this report).

Inherited additional changed files remain: `src-tauri/src/services/provider/mod.rs`, `src/App.tsx`, and new `tests/components/WorkspaceDeepLink.test.tsx`. No existing work was reverted or committed.

## Reusable verification protocol

For future expiry/CAS changes: preserve real failing output before implementation; distinguish migration compatibility from permission to execute unknown old IDs; compare operation identity in addition to revision under mutation locks; inject real SQLite failures after deletion starts; use real activation snapshots with loopback fixtures; distinguish audit retention from recovery ownership; adapt fixture call shapes only with explicit approval, retain behavioral assertions, and run the full frontend/contract/Rust gates again after the last production change.

## Parent integration and cleanup

The parent verified original files against the isolated baseline SHA-256 manifest before merging 13 changed/new files. Existing user edits were preserved. In the original repository, the parent reran typecheck, frontend tests (525 passed), format check, renderer build, contract tests (13 passed), contract scan, Rust formatting, strict all-target Clippy, and Rust tests (2073 passed, 2 existing ignored); all commands returned 0. `git diff --check` passed.

Red/green and merged logs are copied into `docs/reliability-fix-evidence/` for local durable evidence (the existing *.log Git ignore still applies). No secrets were inspected or emitted. Tests use isolated files/loopback fixtures; actual user config directories were not reset.

With user authorization, removed the project-local `release/private-backup-v6-20261012-complete`, coverage output, disposable .DS_Store metadata, and the two unused updater/download manifest scripts. `cargo clean` succeeded, reporting 214543 removed files and 164.0 GiB logical total; logical size is not claimed as physical freed space. Repository disk usage after cleanup is 588M (`du -sh`). Dependencies, dist, source, lockfiles, DMGs, checksums, and rollback artifact remain.

Existing DMGs are older builds and do NOT include these changes. No new DMG/native app was built or installed. No commit or push was performed. Unknown partial file bytes still fail closed rather than forcibly replacing external changes. The shared guard coordinates workspace activation/recovery with ordinary provider add/update/switch (including tray switching), not every conceivable configuration writer.
