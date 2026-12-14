import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, within, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import { workspaceApi, type WorkspaceStatus } from "@/lib/api/workspace";
import {
  DRAFT_STORAGE_KEY,
  readDraftCache,
} from "@/components/workspace/draftStorage";

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    status: vi.fn(),
    models: vi.fn(),
    validate: vi.fn(),
    activate: vi.fn(),
    launch: vi.fn(),
    restore: vi.fn(),
    run: vi.fn(),
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
const api = vi.mocked(workspaceApi);
const initial: WorkspaceStatus = {
  operationEpoch: 0,
  runs: [],
  connections: [
    {
      id: "c",
      name: "Hermes connection",
      baseUrl: "https://fixture.invalid/v1",
      revision: 1,
      credentialConfigured: true,
      protocol: "chat",
    },
  ],
  clients: [
    {
      appId: "hermes",
      installed: true,
      version: "fixture",
      state: "not_configured",
      modelId: null,
      connectionId: null,
      appliedRevision: null,
      message: null,
      actions: [],
    },
  ],
};
beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
  api.status.mockResolvedValue(initial);
  api.models.mockResolvedValue({
    models: ["primary", "backup-1", "backup-2"],
    message: null,
  });
  api.validate.mockImplementation(async (_id, revision, selections) =>
    selections.map((s) => ({
      ...s,
      revision,
      valid: true,
      code: "VALID",
      message: "fixture validation",
      checkedAt: "now",
    })),
  );
  api.activate.mockImplementation(
    async (operationId, connectionId, revision, selections) => {
      const run = {
        operationId,
        connectionId,
        revision,
        state: "completed" as const,
        items: selections.map((s) => ({
          appId: s.appId,
          state: "succeeded" as const,
          code: "APPLIED",
          message: "fixture applied",
        })),
      };
      api.status.mockResolvedValue({
        ...initial,
        runs: [run],
        clients: initial.clients.map((c) => ({
          ...c,
          state: "restart_required",
          connectionId,
          appliedRevision: revision,
          restoreOperationId: operationId,
          modelId: selections[0].modelId,
          modelFallbackPolicy: selections[0].modelFallbackPolicy,
        })),
      });
      return run;
    },
  );
  api.launch.mockResolvedValue({
    appId: "hermes",
    launched: true,
    message: "fixture launch",
  });
  api.restore.mockResolvedValue(initial.clients[0]);
});

describe("Hermes workspace model controls", () => {
  it("applies ordered fallbacks, opens a new session and restores the exact Hermes binding", async () => {
    const user = userEvent.setup();
    render(<BusinessWorkspace />);
    const row = within(
      await screen.findByRole("article", { name: "Hermes客户端" }),
    );
    await waitFor(() => expect(row.getByLabelText("Hermes模型")).toBeEnabled());
    await user.type(row.getByLabelText("Hermes模型"), "primary");
    await user.click(row.getByRole("checkbox", { name: "启用模型降级" }));
    for (const [index, name] of ["backup-1", "backup-2"].entries()) {
      await user.click(row.getByRole("button", { name: "添加备用模型" }));
      await user.type(row.getAllByLabelText("Hermes备用模型")[index], name);
    }
    await user.click(screen.getByRole("button", { name: "仅验证" }));
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    const policy = {
      enabled: true,
      chains: [
        { primaryModel: "primary", fallbackModels: ["backup-1", "backup-2"] },
      ],
    };
    await waitFor(() =>
      expect(api.activate).toHaveBeenCalledWith(expect.any(String), "c", 1, [
        { appId: "hermes", modelId: "primary", modelFallbackPolicy: policy },
      ]),
    );
    expect(api.validate).toHaveBeenCalledWith("c", 1, [
      { appId: "hermes", modelId: "primary", modelFallbackPolicy: policy },
    ]);
    await user.click(
      await row.findByRole("button", { name: "打开新会话 Hermes" }),
    );
    expect(api.launch).toHaveBeenCalledWith("hermes", null, true);
    await user.click(row.getByRole("button", { name: "恢复之前配置" }));
    expect(api.restore).toHaveBeenCalledWith(
      "hermes",
      1,
      api.activate.mock.calls[0][0],
    );
  });

  it("persists independent Hermes model and fallback drafts across remounts", async () => {
    const user = userEvent.setup();
    const mounted = render(<BusinessWorkspace />);
    const row = within(
      await screen.findByRole("article", { name: "Hermes客户端" }),
    );
    await waitFor(() => expect(row.getByLabelText("Hermes模型")).toBeEnabled());
    await user.type(row.getByLabelText("Hermes模型"), "draft-model");
    await user.click(row.getByRole("checkbox", { name: "启用模型降级" }));
    await user.click(row.getByRole("button", { name: "添加备用模型" }));
    await user.type(row.getByLabelText("Hermes备用模型"), "draft-backup");
    mounted.unmount();
    render(<BusinessWorkspace />);
    await waitFor(() =>
      expect(screen.getByLabelText("Hermes模型")).toHaveValue("draft-model"),
    );
    expect(screen.getByLabelText("Hermes备用模型")).toHaveValue("draft-backup");
    expect(api.activate).not.toHaveBeenCalled();
  });

  it("migrates three-client drafts without losing saved models or selecting Hermes", () => {
    const ids = ["claude", "codex", "claude-desktop"];
    const legacy = {
      models: Object.fromEntries(ids.map((id) => [id, `${id}-draft`])),
      enabled: Object.fromEntries(ids.map((id) => [id, true])),
      policies: Object.fromEntries(
        ids.map((id) => [id, { enabled: false, chains: [] }]),
      ),
    };
    localStorage.setItem(
      DRAFT_STORAGE_KEY,
      JSON.stringify({ version: 1, selectedId: "c", drafts: { c: legacy } }),
    );
    const migrated = readDraftCache().drafts.c;
    expect(migrated.models.codex).toBe("codex-draft");
    expect(migrated.models.hermes).toBe("");
    expect(migrated.enabled.hermes).toBe(false);
    expect(migrated.policies.hermes).toEqual({ enabled: false, chains: [] });
  });
});
