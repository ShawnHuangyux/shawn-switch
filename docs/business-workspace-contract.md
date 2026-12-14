# Business workspace contract v1 (frozen for implementation)

Scope: execute business-user-macos-execution-plan.md S1–S7 locally, preserving all uncommitted changes. No push, real credential/config changes or official installation overwrite. Prior Desktop fixes remain. New candidate version 3.92.0, Apple Silicon ad-hoc.

## Ownership

Coordinator: this document, src/lib/api/workspace.ts, App.tsx, services/mod.rs, commands/mod.rs, lib.rs registration/startup, effective-provider hook integration, package/Cargo/Tauri versions, release/build verification.
Backend agent: new src-tauri/src/services/workspace.rs and src-tauri/src/commands/workspace.rs; new module tests. May propose but NOT edit coordinator files/schema/provider_router/locale.
Frontend agent: new src/components/workspace/BusinessWorkspace.tsx and tests/components/BusinessWorkspace.test.tsx. May not edit App.tsx/API/locale.
Independent reviewer: read-only final implementation and requirements mapping; coordinator applies findings.
One child at a time due provider quota; coordinator works disjoint files while child works.

## IPC: camelCase fields; appId uses claude, codex, claude-desktop

workspace_status() -> WorkspaceStatus
workspace_save_connection(draft: ConnectionDraft, expectedRevision: number|null) -> ConnectionSummary
workspace_models(connectionId: string, revision: number) -> ModelDiscovery
workspace_validate(connectionId: string, revision: number, selections: Selection[]) -> ValidationResult[]
workspace_activate(operationId: string, connectionId: string, revision: number, selections: Selection[]) -> ActivationRun
workspace_run(operationId: string) -> ActivationRun|null
workspace_cancel(operationId: string) -> ActivationRun|null
workspace_launch(appId: AppId, workspace: string|null) -> LaunchResult
workspace_restore(appId: AppId, expectedAppliedRevision: number) -> ClientStatus
workspace_diagnostics() -> string (redacted JSON; no secrets or request/response bodies)

ConnectionDraft {id?: string, name: string, baseUrl: string, apiKey?: string, protocol: 'messages'|'chat'|'responses'}
ConnectionSummary {id, name, baseUrl, revision: number, credentialConfigured: boolean, protocol}; NEVER apiKey in summary/status/errors. Empty unchanged key on edit retains existing key.
Selection {appId, modelId}; exactly selected clients processed; model may be manual.
ClientStatus {appId, installed: boolean, version: string|null, state: 'not_configured'|'configured'|'restart_required'|'needs_repair'|'not_installed', modelId: string|null, connectionId: string|null, appliedRevision: number|null, message: string|null, actions: string[]}
WorkspaceStatus {connections: ConnectionSummary[], clients: ClientStatus[], runs: ActivationRun[]}
ModelDiscovery {models: string[], message: string|null}; models endpoint failure != model invalid.
ValidationResult {appId, modelId, revision: number, valid: boolean, code: string, message: string, checkedAt: string}; actual bounded text authentication request, no traffic-based success inference. Explicit validate click authorizes usage.
ActivationItem {appId, state: 'succeeded'|'failed'|'cancelled', code: string, message: string}
ActivationRun {operationId, connectionId, revision: number, state: 'running'|'completed'|'cancelled'|'needs_recovery', items: ActivationItem[]}
LaunchResult {appId, launched: boolean, message: string}; reports opened/submitted CLI entry not answer success; no kill. Use allowlisted targets/arg arrays and quoted AppleScript arguments, never arbitrary shell input or key on command line.

## Persistence and safety

Use existing DB settings namespace for durable versioned workspace document, avoiding new tables/schema migration collision. Verify latest actual schema. Credentials are backend-only in settings document, plain DB at rest as existing providers; do NOT claim Keychain/encryption. Tighten relevant files to owner-only. Immutable connection revisions and each binding's applied revision retained; edits do not invalidate live active revisions. Provider rows are keyless owned projections containing shared revision reference in settingsConfig; production effective-provider resolution uses connection revision, not independently editable key copies. Existing unowned provider behavior unchanged. Resolver must be integrated in DB get_provider_by_id/get_all_providers or all production consumption sites; coordinator owns integration based on agent findings.

Serial backend coordinator, operation journal persisted before mutation, operation-id payload identity check, snapshots/fingerprints of actually touched files, per-client compensation guarded against external edits. Crash leaves needs_recovery not pretend succeeded; startup/status recovers or flags safely. Retry is fresh operation for only failed selections; successful existing clients unaffected. Cancellation persistent at safe boundary. Default new providers no model fallback/semantic-loss optimizations; old options never reset. Snapshot captures previous current provider/settings and live file(s) incl Desktop profile/meta. Restoration requires expected applied revision and fingerprint match. No network request sends auth across redirects; URL http/https only, no userinfo/query/fragment. Probe endpoint joins preserve custom paths, existing /v1, explicit protocol.

## Product

Default startup workspace, focused company connection first; 3 persistent client rows with selection, model, state, open/restore. Connection form URL/key/name(optional default) only plus compatibility protocol selector in collapsed advanced area; model discovery fallback manual entry. Explain validation company quota. Edit connection, other connections, independent bindings, failed-only retry, diagnose and restore. Old provider/settings UI retained behind explicit Advanced entry without resetting settings. At 900x600/1000x650 key status/main action visible, scroll if needed. No fake response-success or installation-success.

## Testing/acceptance

Coordinator approves ADDING real behavioral tests, never weakening existing assertions. Backend TDD RED/GREEN logs, fake keys and isolated home/DB. Frontend tests mock IPC only prove UI. Native installed candidate test via isolated home, NOT real clients. Company 3-client text/tool tests, 5 users and Developer ID notarization external dependencies if unavailable; label pending, continue code/build candidate. Must build new app/dmg, verify signature/resources/arm64/version, readonly mount, copy to isolated install location, launch installed app and read actual UI/native evidence; SHA256 and install/recovery report.
