import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ask } from "@tauri-apps/plugin-dialog";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import { workspaceApi, type WorkspaceStatus } from "@/lib/api/workspace";

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    status: vi.fn(),
    models: vi.fn(),
    save: vi.fn(),
    validate: vi.fn(),
    activate: vi.fn(),
    launch: vi.fn(),
    run: vi.fn(),
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), ask: vi.fn() }));
const api = vi.mocked(workspaceApi);
const initial: WorkspaceStatus = {
  operationEpoch: 0,
  connections: ["a", "b"].map((id) => ({
    id,
    name: `连接${id.toUpperCase()}`,
    baseUrl: `https://${id}.invalid`,
    revision: 1,
    credentialConfigured: true,
    protocol: "messages",
  })),
  clients: [
    {
      appId: "codex",
      installed: true,
      version: null,
      state: "configured",
      modelId: "model-a",
      connectionId: "a",
      appliedRevision: 1,
      message: null,
      actions: [],
    },
  ],
  runs: [],
};
const row = () => within(screen.getByRole("article", { name: "Codex客户端" }));
beforeEach(() => {
  vi.resetAllMocks();
  api.status.mockResolvedValue(initial);
  api.models.mockResolvedValue({
    models: ["model-a", "model-b"],
    message: null,
  });
  api.launch.mockResolvedValue({
    appId: "codex",
    launched: true,
    message: "opened",
  });
  api.activate.mockResolvedValue({
    operationId: "op",
    connectionId: "b",
    revision: 1,
    state: "completed",
    items: [
      { appId: "codex", state: "succeeded", code: "OK", message: "applied" },
    ],
  });
});
async function switchToB() {
  await screen.findByText("连接A");
  await userEvent.click(screen.getByText("其他连接（1）"));
  await userEvent.click(screen.getByRole("button", { name: "连接B" }));
}

describe("draft versus applied binding", () => {
  it("labels the selection separately and opens the applied connection without silently applying a draft", async () => {
    render(<BusinessWorkspace />);
    await switchToB();
    expect(screen.getByText("已选连接：连接B · 修订 1")).toBeInTheDocument();
    expect(row().getByText(/尚未应用/)).toBeInTheDocument();
    expect(
      row().getByText(/已应用配置：连接A · v1 · 主模型 model-a/),
    ).toBeInTheDocument();
    expect(row().getByText(/打开将使用已应用配置/)).toBeInTheDocument();
    await userEvent.click(row().getByRole("button", { name: "打开 Codex" }));
    expect(api.launch).toHaveBeenCalledWith("codex", null, false);
    expect(api.activate).not.toHaveBeenCalled();
    expect(row().getByText(/尚未应用/)).toBeInTheDocument();
  });

  async function editModel(value: string) {
    const input = await screen.findByLabelText("Codex模型");
    await userEvent.clear(input);
    if (value) await userEvent.type(input, value);
  }

  function applyWithStatus(
    state: "configured" | "restart_required",
    overrides: Partial<WorkspaceStatus["clients"][number]> = {},
  ) {
    api.activate.mockImplementation(
      async (operationId, connectionId, revision, selections) => {
        const [selection] = selections;
        api.status.mockResolvedValue({
          ...initial,
          clients: [
            {
              ...initial.clients[0],
              modelId: selection.modelId,
              modelFallbackPolicy: selection.modelFallbackPolicy,
              state,
              ...overrides,
            },
          ],
        });
        return {
          operationId,
          connectionId,
          revision,
          state: "completed",
          items: [
            {
              appId: "codex",
              state: "succeeded",
              code: "OK",
              message: "applied",
            },
          ],
        };
      },
    );
  }

  it("commits only the Codex card's final model before opening the closed client", async () => {
    api.status.mockResolvedValue({
      ...initial,
      clients: [initial.clients[0], { ...initial.clients[0], appId: "claude" }],
    });
    applyWithStatus("configured");
    render(<BusinessWorkspace />);
    await screen.findByText("连接A");
    await editModel("discard-this");
    await editModel("model-b");
    expect(api.activate).not.toHaveBeenCalled();
    expect(api.launch).not.toHaveBeenCalled();
    expect(ask).not.toHaveBeenCalled();
    await userEvent.click(row().getByRole("button", { name: /打开 Codex/ }));
    expect(api.activate).toHaveBeenCalledExactlyOnceWith(
      expect.any(String),
      "a",
      1,
      [{ appId: "codex", modelId: "model-b" }],
    );
    await waitFor(() =>
      expect(api.launch).toHaveBeenCalledWith("codex", null, false),
    );
    expect(ask).not.toHaveBeenCalled();
  });

  it.each([true, false])(
    "asks before restarting for a fallback-only edit (confirm=%s)",
    async (restart) => {
      vi.mocked(ask).mockResolvedValue(restart);
      applyWithStatus("restart_required");
      render(<BusinessWorkspace />);
      await screen.findByText("连接A");
      await userEvent.click(
        row().getByRole("checkbox", { name: "启用模型降级" }),
      );
      await userEvent.click(
        row().getByRole("button", { name: "添加备用模型" }),
      );
      await userEvent.type(row().getByLabelText("Codex备用模型"), "backup-b");
      expect(ask).not.toHaveBeenCalled();
      expect(api.activate).not.toHaveBeenCalled();
      await userEvent.click(row().getByRole("button", { name: /打开 Codex/ }));
      expect(api.activate).toHaveBeenCalledExactlyOnceWith(
        expect.any(String),
        "a",
        1,
        [
          {
            appId: "codex",
            modelId: "model-a",
            modelFallbackPolicy: {
              enabled: true,
              chains: [
                { primaryModel: "model-a", fallbackModels: ["backup-b"] },
              ],
            },
          },
        ],
      );
      await waitFor(() => expect(ask).toHaveBeenCalledTimes(1));
      if (restart) expect(api.launch).toHaveBeenCalledWith("codex", null, true);
      else expect(api.launch).not.toHaveBeenCalled();
    },
  );

  it.each(["rejected", "stale", "unknown"] as const)(
    "leaves Codex alone when applying a card edit is %s",
    async (outcome) => {
      if (outcome === "stale")
        applyWithStatus("restart_required", { modelId: "model-a" });
      if (outcome === "rejected")
        api.activate.mockResolvedValue({
          operationId: "op",
          connectionId: "a",
          revision: 1,
          state: "completed",
          items: [
            {
              appId: "codex",
              state: "failed",
              code: "MODEL",
              message: "unavailable",
            },
          ],
        });
      render(<BusinessWorkspace />);
      await screen.findByText("连接A");
      await editModel("model-b");
      if (outcome === "unknown")
        api.status.mockRejectedValue(new Error("offline"));
      await userEvent.click(row().getByRole("button", { name: /打开 Codex/ }));
      expect(api.activate).toHaveBeenCalledTimes(1);
      expect(api.launch).not.toHaveBeenCalled();
      expect(ask).not.toHaveBeenCalled();
    },
  );

  it("never opens with the old model after clearing the current model", async () => {
    render(<BusinessWorkspace />);
    await screen.findByText("连接A");
    await editModel("");
    await userEvent.click(row().getByRole("button", { name: /打开 Codex/ }));
    expect(api.activate).not.toHaveBeenCalled();
    expect(api.launch).not.toHaveBeenCalled();
    expect(ask).not.toHaveBeenCalled();
  });

  it("detects model changes and clears the pending marker on undo", async () => {
    render(<BusinessWorkspace />);
    await screen.findByText("连接A");
    expect(
      within(
        screen.getByRole("article", { name: "Claude Code客户端" }),
      ).queryByText(/尚未应用/),
    ).not.toBeInTheDocument();
    expect(row().queryByText(/尚未应用/)).not.toBeInTheDocument();
    const model = screen.getByLabelText("Codex模型");
    await userEvent.clear(model);
    await userEvent.type(model, "model-b");
    expect(row().getByText(/尚未应用/)).toBeInTheDocument();
    await userEvent.clear(model);
    await userEvent.type(model, "model-a");
    expect(row().queryByText(/尚未应用/)).not.toBeInTheDocument();
  });

  it("detects fallback changes even when the main model stays unchanged", async () => {
    render(<BusinessWorkspace />);
    await screen.findByText("连接A");
    await userEvent.click(
      row().getByRole("checkbox", { name: "启用模型降级" }),
    );
    await userEvent.click(row().getByRole("button", { name: "添加备用模型" }));
    await userEvent.type(screen.getByLabelText("Codex备用模型"), "model-b");
    expect(row().getByText(/尚未应用/)).toBeInTheDocument();
    await userEvent.click(
      row().getByRole("checkbox", { name: "启用模型降级" }),
    );
    expect(row().queryByText(/尚未应用/)).not.toBeInTheDocument();
  });

  it("detects a newer saved revision and distinguishes an unchecked client", async () => {
    api.status.mockResolvedValue({
      ...initial,
      connections: initial.connections.map((c) => ({ ...c, revision: 2 })),
    });
    render(<BusinessWorkspace />);
    await screen.findByText("连接A");
    expect(row().getByText(/尚未应用/)).toBeInTheDocument();
    await userEvent.click(row().getByRole("checkbox", { name: "Codex" }));
    expect(row().getByText(/未选中，不会应用/)).toBeInTheDocument();
  });

  it("only updates the binding after backend status confirms it and preserves restart guidance", async () => {
    render(<BusinessWorkspace />);
    await switchToB();
    await userEvent.type(screen.getByLabelText("Codex模型"), "model-b");
    api.status.mockResolvedValue({
      ...initial,
      clients: initial.clients.map((c) => ({
        ...c,
        connectionId: "b",
        modelId: "model-b",
        state: "restart_required",
      })),
    });
    await userEvent.click(screen.getByRole("button", { name: "检查并应用" }));
    await waitFor(() =>
      expect(row().queryByText(/尚未应用/)).not.toBeInTheDocument(),
    );
    expect(
      row().getByText(/已应用配置：连接B · v1 · 主模型 model-b/),
    ).toBeInTheDocument();
    expect(row().getByText(/重启后加载已应用配置/)).toBeInTheDocument();
    expect(api.launch).not.toHaveBeenCalled();
  });

  it("does not treat a successful operation receipt alone as a confirmed new binding", async () => {
    render(<BusinessWorkspace />);
    await switchToB();
    await userEvent.type(screen.getByLabelText("Codex模型"), "model-b");
    await userEvent.click(screen.getByRole("button", { name: "检查并应用" }));
    await waitFor(() => expect(api.activate).toHaveBeenCalled());
    expect(row().getByText(/尚未应用/)).toBeInTheDocument();
    expect(row().getByText(/已应用配置：连接A/)).toBeInTheDocument();
  });

  it("labels cached bindings as unconfirmed when synchronization fails", async () => {
    render(<BusinessWorkspace />);
    await switchToB();
    await userEvent.type(screen.getByLabelText("Codex模型"), "model-b");
    api.status.mockRejectedValue(new Error("offline"));
    await userEvent.click(screen.getByRole("button", { name: "检查并应用" }));
    await screen.findByText(/配置已提交；状态同步失败/);
    expect(row().getByText(/上次记录（待确认）/)).toBeInTheDocument();
    expect(row().queryByText(/打开将使用已应用配置/)).not.toBeInTheDocument();
    expect(row().getByRole("button", { name: "打开 Codex" })).toBeDisabled();
  });

  it("updates successful clients independently while a failed client retains its old binding", async () => {
    const twoClients: WorkspaceStatus = {
      ...initial,
      clients: [
        initial.clients[0],
        { ...initial.clients[0], appId: "claude-desktop" },
      ],
    };
    api.status.mockResolvedValue(twoClients);
    api.activate.mockResolvedValue({
      operationId: "partial",
      connectionId: "b",
      revision: 1,
      state: "completed",
      items: [
        { appId: "codex", state: "succeeded", code: "OK", message: "applied" },
        {
          appId: "claude-desktop",
          state: "failed",
          code: "ERROR",
          message: "failed",
        },
      ],
    });
    render(<BusinessWorkspace />);
    await switchToB();
    await userEvent.type(screen.getByLabelText("Codex模型"), "model-b");
    await userEvent.type(
      screen.getByLabelText("Claude Desktop模型"),
      "model-b",
    );
    api.status.mockResolvedValue({
      ...twoClients,
      clients: twoClients.clients.map((c) =>
        c.appId === "codex"
          ? { ...c, connectionId: "b", modelId: "model-b" }
          : c,
      ),
    });
    await userEvent.click(screen.getByRole("button", { name: "检查并应用" }));
    await waitFor(() =>
      expect(row().queryByText(/尚未应用/)).not.toBeInTheDocument(),
    );
    const failed = within(
      screen.getByRole("article", { name: "Claude Desktop客户端" }),
    );
    expect(failed.getByText(/尚未应用/)).toBeInTheDocument();
    expect(failed.getByText(/已应用配置：连接A/)).toBeInTheDocument();
    expect(row().getByText(/已应用配置：连接B/)).toBeInTheDocument();
  });

  it.each(["not_configured", "needs_repair", "not_installed"] as const)(
    "does not promise a working binding for %s",
    async (state) => {
      api.status.mockResolvedValue({
        ...initial,
        clients: initial.clients.map((c) => ({ ...c, state })),
      });
      render(<BusinessWorkspace />);
      await screen.findByText("连接A");
      expect(row().queryByText(/打开将使用已应用配置/)).not.toBeInTheDocument();
      expect(row().getByText(/上次记录（待确认）/)).toBeInTheDocument();
    },
  );
});
