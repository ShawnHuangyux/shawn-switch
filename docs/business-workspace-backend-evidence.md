# Backend workspace evidence

Implemented files:

- `src-tauri/src/services/workspace.rs`
- `src-tauri/src/commands/workspace.rs`

Public service integration points for the coordinator:

- `resolve_provider(db, app_type, provider) -> Result<Provider, AppError>` reads only the versioned `business_workspace_v1` settings document. It never calls provider DAO methods.
- `is_workspace_provider(&Provider) -> bool` identifies the `settingsConfig.ccSwitchWorkspace.connectionId` marker.
- `redact_provider(&mut Provider)` removes resolved credential/config fields while retaining the ownership reference.
- `projection_for_storage(&Provider) -> Provider` clones and normalizes an owned provider to a keyless projection.

Frozen command signatures are exposed by the command module with camelCase payload names:

`workspace_status`, `workspace_save_connection(draft, expectedRevision)`, `workspace_models(connectionId, revision)`, `workspace_validate(connectionId, revision, selections)`, `workspace_activate(operationId, connectionId, revision, selections)`, `workspace_run(operationId)`, `workspace_cancel(operationId)`, `workspace_launch(appId, workspace)`, `workspace_restore(appId, expectedAppliedRevision)`, and `workspace_diagnostics`.

TDD evidence (raw logs under `$TMPDIR/cc-switch-workspace-evidence`):

- `cargo test services::workspace::tests --lib --no-fail-fast`: 4 passed.
- `cargo test --lib --no-fail-fast`: 1943 passed, 0 failed, 2 ignored.
- `cargo check --lib`: exit 0.

Covered behavior includes URL/userinfo/query/fragment rejection, redacted owned projections, expected-revision conflict protection, immutable old-revision resolution, isolated-home fixture activation, snapshot fingerprint conflict during restore, no redirect HTTP clients, bounded model/validation requests, and allowlisted client launch targets.

Known boundary: provider DAO save/list/get integration and frontend stripping/advanced-edit rejection are coordinator-owned. The coordinator should call `projection_for_storage` before writing owned rows, call `resolve_provider` outside the DB connection mutex on reads, and call `redact_provider` before returning owned rows to the frontend.
