/** Renderer-only test fixture. No company API calls or client process launches. */
import { createRoot } from "react-dom/client";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import type {
  ActivationRun,
  ConnectionDraft,
  ConnectionSummary,
  WorkspaceAppId,
  WorkspaceSelection,
  WorkspaceStatus,
} from "@/lib/api/workspace";
import "@/index.css";

type Call = { command: string; args: Record<string, unknown> };
const calls: Call[] = [];
const hermesFixture = new URLSearchParams(location.search).has("hermes");
const installedApp = hermesFixture ? "hermes" : "codex";
let status: WorkspaceStatus = {
  operationEpoch: 0,
  connections: [],
  clients: (
    ["claude", "codex", "claude-desktop", "hermes"] as WorkspaceAppId[]
  ).map((appId) => ({
    appId,
    installed: appId === installedApp,
    version: "UI fixture",
    state: appId === installedApp ? "not_configured" : "not_installed",
    modelId: null,
    connectionId: null,
    appliedRevision: null,
    message: null,
    actions: [],
  })),
  runs: [],
};
const controls = {
  calls,
  reliabilityRecords: [] as Array<Record<string, unknown>>,
  reliabilityEvents: undefined as
    | {
        appId: string;
        connectionId: string;
        revision: number;
        operationId: string;
        events: import("@/lib/api/workspace").RouteEvent[];
      }
    | undefined,
  failReliability: false,
  remount: () => {},
  failNextValidation: false,
  failNextApply: false,
  failNextRunRead: false,
  failNextWindowWrite: false,
  silentStartup: false,
  gates: {} as Partial<Record<string, Promise<void>>>,
  standardMode: false,
  codexRunning: true,
  acceptRestart: false,
  failNextStatus: false,
  holdValidation: false,
  releaseValidation: () => {},
};
Object.defineProperty(window, "__WORKSPACE_E2E__", { value: controls });
const pause = (ms: number) => new Promise((resolve) => setTimeout(resolve, ms));
const copied = <T,>(value: T): T => structuredClone(value);

async function invoke(command: string, args: Record<string, unknown> = {}) {
  calls.push({ command, args: copied(args) });
  if (controls.gates[command]) await controls.gates[command];
  switch (command) {
    case "get_settings":
      return {
        minimizeToTrayOnClose: true,
        silentStartup: controls.silentStartup,
      };
    case "get_auto_launch_status":
      return false;
    case "set_window_preference":
      if (controls.failNextWindowWrite) {
        controls.failNextWindowWrite = false;
        throw new Error("UI_FIXTURE_PERMISSION_DENIED");
      }
      if (args.field === "silentStartup")
        controls.silentStartup = Boolean(args.enabled);
      return;
    case "workspace_reliability":
      if (
        args.expectedOperationId !==
        (status.clients.find((client) => client.appId === args.appId)
          ?.restoreOperationId ?? null)
      )
        return { records: [] };
      if (controls.failReliability)
        throw new Error("UI_FIXTURE_RELIABILITY_UNAVAILABLE");
      return {
        events:
          controls.reliabilityEvents &&
          copied(
            controls.reliabilityEvents.appId === args.appId &&
              controls.reliabilityEvents.connectionId === args.connectionId &&
              controls.reliabilityEvents.revision === args.appliedRevision &&
              controls.reliabilityEvents.operationId ===
                args.expectedOperationId
              ? controls.reliabilityEvents.events
              : [],
          ),
        records: copied(
          controls.reliabilityRecords.filter(
            (record) =>
              record.appId === args.appId &&
              record.connectionId === args.connectionId &&
              record.revision === args.appliedRevision,
          ),
        ),
      };
    case "workspace_status":
      if (controls.failNextStatus) {
        controls.failNextStatus = false;
        throw new Error("UI_FIXTURE_STATUS_UNAVAILABLE");
      }
      return copied(status);
    case "workspace_save_connection": {
      await pause(80);
      const draft = args.draft as ConnectionDraft;
      const existing = status.connections.find((c) => c.id === draft.id);
      const saved: ConnectionSummary = {
        id:
          existing?.id ??
          (status.connections.length
            ? `fixture-connection-${status.connections.length + 1}`
            : "fixture-connection"),
        name: draft.name,
        baseUrl: draft.baseUrl,
        protocol: draft.protocol,
        revision: existing ? existing.revision + 1 : 1,
        credentialConfigured: true,
      };
      status = {
        ...status,
        connections: existing
          ? status.connections.map((c) => (c.id === saved.id ? saved : c))
          : [...status.connections, saved],
      };
      return copied(saved);
    }
    case "workspace_models":
      await pause(80);
      return { models: ["company-model", "reasoning-model"], message: null };
    case "workspace_validate": {
      if (controls.holdValidation) {
        await new Promise<void>((resolve) => {
          controls.releaseValidation = resolve;
        });
      }
      await pause(200);
      if (controls.failNextValidation) {
        controls.failNextValidation = false;
        throw new Error("UI_FIXTURE_TIMEOUT：模拟验证超时，可重试");
      }
      return (args.selections as WorkspaceSelection[]).map((selection) => ({
        ...selection,
        revision: args.revision,
        valid: true,
        code: "VALID",
        message: "UI mock 验证完成；不是模型服务结果",
        checkedAt: new Date().toISOString(),
      }));
    }
    case "workspace_activate": {
      await pause(200);
      const selections = args.selections as WorkspaceSelection[];
      const message = controls.standardMode
        ? "配置及文本路径通过；high 未通过验证（MODEL_UNAVAILABLE），已使用标准模式。真实客户端任务待执行"
        : "UI mock 应用完成；未写入真实客户端";
      const run: ActivationRun = {
        operationId: args.operationId as string,
        connectionId: args.connectionId as string,
        revision: args.revision as number,
        state: "completed",
        items: selections.map(({ appId }) => ({
          appId,
          state: "succeeded",
          code: "APPLIED",
          message,
        })),
      };
      if (controls.failNextApply) {
        controls.failNextApply = false;
        const failed: ActivationRun = {
          ...run,
          items: run.items.map((item) => ({
            ...item,
            state: "failed",
            code: "TIMEOUT",
            message: "模拟应用超时",
          })),
        };
        status = { ...status, runs: [...status.runs, failed] };
        return copied(failed);
      }
      status = {
        ...status,
        runs: [...status.runs, run],
        clients: status.clients.map((client) => {
          const selection = selections.find(
            (item) => item.appId === client.appId,
          );
          return selection
            ? {
                ...client,
                state:
                  client.appId === "codex" && !controls.codexRunning
                    ? "configured"
                    : "restart_required",
                modelId: selection.modelId,
                modelFallbackPolicy: selection.modelFallbackPolicy ?? null,
                connectionId: run.connectionId,
                appliedRevision: run.revision,
                restoreOperationId: run.operationId,
                message,
              }
            : client;
        }),
      };
      // A successful journal commit can precede delivery of the activation response.
      if (controls.gates.activationReply) await controls.gates.activationReply;
      return copied(run);
    }
    case "plugin:dialog|ask":
      return controls.acceptRestart;
    case "workspace_launch":
      status = {
        ...status,
        clients: status.clients.map((client) =>
          client.appId === args.appId
            ? { ...client, state: "configured" }
            : client,
        ),
      };
      return {
        appId: args.appId,
        launched: true,
        message: "UI mock 启动已记录；未打开真实客户端",
      };
    case "workspace_diagnostics":
      return "模拟诊断信息";
    case "workspace_cancel":
    case "workspace_run":
      if (controls.failNextRunRead) {
        controls.failNextRunRead = false;
        throw new Error("UI_FIXTURE_RUN_UNAVAILABLE");
      }
      return copied(
        status.runs.find((run) => run.operationId === args.operationId) ?? null,
      );
    default:
      throw new Error(`Unhandled UI fixture IPC: ${command}`);
  }
}
Object.defineProperty(window, "__TAURI_INTERNALS__", { value: { invoke } });

const root = createRoot(document.getElementById("root")!);
let mountVersion = 0;
const renderWorkspace = () =>
  root.render(
    <>
      <div
        role="note"
        style={{
          position: "fixed",
          top: 0,
          right: 0,
          left: 0,
          zIndex: 100,
          background: "#fff2a8",
          padding: "4px 10px",
          fontSize: 12,
        }}
      >
        UI 模拟验收：真实 React 组件 + mock Tauri
        IPC；没有调用模型或打开客户端。
      </div>
      <BusinessWorkspace key={mountVersion} />
    </>,
  );

controls.remount = () => {
  mountVersion += 1;
  renderWorkspace();
};
renderWorkspace();
