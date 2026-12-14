import { invoke } from "@tauri-apps/api/core";

export type WorkspaceAppId = "claude" | "codex" | "claude-desktop" | "hermes";
export type ConnectionProtocol = "messages" | "chat" | "responses";
export interface ConnectionDraft {
  id?: string;
  name: string;
  baseUrl: string;
  apiKey?: string;
  protocol: ConnectionProtocol;
}
export interface ConnectionSummary {
  id: string;
  name: string;
  baseUrl: string;
  revision: number;
  credentialConfigured: boolean;
  protocol: ConnectionProtocol;
}
export interface WorkspaceSelection {
  appId: WorkspaceAppId;
  modelId: string;
  modelFallbackPolicy?: ModelFallbackPolicy | null;
}
export interface ModelFallbackChain {
  primaryModel: string;
  fallbackModels?: string[];
}
export interface ModelFallbackPolicy {
  enabled: boolean;
  chains: ModelFallbackChain[];
}
export interface WorkspaceClientStatus {
  appId: WorkspaceAppId;
  installed: boolean;
  version: string | null;
  state:
    | "not_configured"
    | "configured"
    | "restart_required"
    | "needs_repair"
    | "not_installed";
  modelId: string | null;
  modelFallbackPolicy?: ModelFallbackPolicy | null;
  connectionId: string | null;
  appliedRevision: number | null;
  restoreOperationId?: string | null;
  message: string | null;
  actions: string[];
}
export interface ValidationResult {
  appId: WorkspaceAppId;
  modelId: string;
  revision: number;
  valid: boolean;
  code: string;
  message: string;
  checkedAt: string;
}
export interface ActivationItem {
  appId: WorkspaceAppId;
  state: "succeeded" | "failed" | "cancelled";
  code: string;
  message: string;
}
export interface ActivationRun {
  operationId: string;
  connectionId: string;
  revision: number;
  state: "running" | "completed" | "cancelled" | "needs_recovery";
  items: ActivationItem[];
}
export interface WorkspaceStatus {
  operationEpoch: number;
  connections: ConnectionSummary[];
  clients: WorkspaceClientStatus[];
  runs: ActivationRun[];
}
export interface ModelDiscovery {
  models: string[];
  message: string | null;
}
export interface LaunchResult {
  appId: WorkspaceAppId;
  launched: boolean;
  message: string;
}
export interface ModelObservation {
  id: number;
  appId: WorkspaceAppId;
  connectionId: string;
  revision: number;
  providerId: string;
  fromModel: string | null;
  toModel: string;
  occurredAt: string;
  kind: "fallback" | "primary";
  reason: "priority_route_unavailable" | "primary_response";
  outcome: "response_started";
}
export type RouteCause =
  | "timeout"
  | "sustained_slow"
  | "cooldown"
  | "probe_in_flight"
  | "circuit_open"
  | "model_rejected"
  | "provider_unavailable"
  | "multiple_priority_routes"
  | "unknown";

export type RouteStop =
  | "exhausted"
  | "budget"
  | "attempt_cap"
  | "scan_limit"
  | "depth_limit"
  | "all_deferred"
  | "request_stopped"
  | "unknown";

export interface RouteStep {
  tier: number;
  model: string | null;
  disposition: "failed" | "skipped" | "response_started";
  cause: RouteCause | null;
}

interface RouteEventTime {
  id: number;
  occurredAt: string;
}

export interface RouteRequest extends RouteEventTime {
  type: "request";
  requestId: number;
  primaryModel: string | null;
  result:
    | "primary_response"
    | "fallback_response"
    | "no_response"
    | "cancelled";
  responseModel: string | null;
  cause: RouteCause | null;
  lastFailure: RouteCause | null;
  stop: RouteStop | null;
  sent: number;
  skipped: number;
  steps: RouteStep[];
  omitted: number;
  allCandidatesFailed: boolean;
}

export interface RouteTransition extends RouteEventTime {
  type: "transition";
  model: string;
  profile: string;
  change: "cooling_started" | "probe_progress" | "priority_restored";
  cause: RouteCause | null;
}

export type RouteEvent = RouteRequest | RouteTransition;

export interface WorkspaceReliability {
  events?: RouteEvent[];
  records: ModelObservation[];
}
export const workspaceApi = {
  reliability: (
    appId: WorkspaceAppId,
    connectionId: string,
    appliedRevision: number,
    expectedOperationId?: string | null,
  ) =>
    invoke<WorkspaceReliability>("workspace_reliability", {
      appId,
      connectionId,
      appliedRevision,
      expectedOperationId: expectedOperationId ?? null,
    }),
  status: () => invoke<WorkspaceStatus>("workspace_status"),
  save: (draft: ConnectionDraft, expectedRevision: number | null) =>
    invoke<ConnectionSummary>("workspace_save_connection", {
      draft,
      expectedRevision,
    }),
  models: (connectionId: string, revision: number) =>
    invoke<ModelDiscovery>("workspace_models", { connectionId, revision }),
  validate: (
    connectionId: string,
    revision: number,
    selections: WorkspaceSelection[],
  ) =>
    invoke<ValidationResult[]>("workspace_validate", {
      connectionId,
      revision,
      selections,
    }),
  activate: (
    operationId: string,
    connectionId: string,
    revision: number,
    selections: WorkspaceSelection[],
  ) =>
    invoke<ActivationRun>("workspace_activate", {
      operationId,
      connectionId,
      revision,
      selections,
    }),
  run: (operationId: string) =>
    invoke<ActivationRun | null>("workspace_run", { operationId }),
  cancel: (operationId: string) =>
    invoke<ActivationRun | null>("workspace_cancel", { operationId }),
  launch: (
    appId: WorkspaceAppId,
    workspace: string | null = null,
    restart = false,
  ) => invoke<LaunchResult>("workspace_launch", { appId, workspace, restart }),
  restore: (
    appId: WorkspaceAppId,
    expectedAppliedRevision: number,
    expectedOperationId: string | null = null,
  ) =>
    invoke<WorkspaceClientStatus>("workspace_restore", {
      appId,
      expectedAppliedRevision,
      expectedOperationId,
    }),
  diagnostics: () => invoke<string>("workspace_diagnostics"),
};
