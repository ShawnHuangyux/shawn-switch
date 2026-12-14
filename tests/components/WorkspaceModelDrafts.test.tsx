import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import {
  workspaceApi,
  type ModelDiscovery,
  type WorkspaceStatus,
} from "@/lib/api/workspace";

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    status: vi.fn(),
    models: vi.fn(),
    activate: vi.fn(),
    validate: vi.fn(),
    run: vi.fn(),
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
const api = vi.mocked(workspaceApi);
const initial: WorkspaceStatus = {
  operationEpoch: 0,
  connections: [
    {
      id: "a",
      name: "Connection A",
      baseUrl: "https://a.invalid",
      revision: 1,
      credentialConfigured: true,
      protocol: "messages",
    },
  ],
  clients: [
    {
      appId: "claude",
      installed: true,
      version: null,
      state: "configured",
      modelId: "saved-model",
      connectionId: "a",
      appliedRevision: 1,
      message: null,
      actions: [],
    },
  ],
  runs: [],
};
beforeEach(() => {
  vi.resetAllMocks();
  api.status.mockResolvedValue(initial);
  api.models.mockResolvedValue({ models: ["saved-model"], message: null });
  api.activate.mockResolvedValue({
    operationId: "op",
    connectionId: "a",
    revision: 1,
    state: "completed",
    items: [],
  });
  api.validate.mockResolvedValue([]);
  api.run.mockResolvedValue(null);
});

describe("workspace model drafts", () => {
  it("requires a main model before adding a backup and never creates an empty primary chain", async () => {
    const user = userEvent.setup();
    api.status.mockResolvedValue({
      ...initial,
      clients: initial.clients.map((client) => ({ ...client, modelId: null })),
    });
    render(<BusinessWorkspace />);
    await screen.findByText("Connection A");
    await user.click(
      screen.getAllByRole("checkbox", { name: "启用模型降级" })[0],
    );
    const add = screen.getByRole("button", { name: "添加备用模型" });
    expect(add).toBeDisabled();
    await user.click(add);
    expect(
      screen.queryByLabelText("Claude Code备用模型"),
    ).not.toBeInTheDocument();
    await user.type(screen.getByLabelText("Claude Code模型"), "primary");
    await user.click(add);
    await user.type(screen.getByLabelText("Claude Code备用模型"), "backup");
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(
      api.activate.mock.calls[0][3][0].modelFallbackPolicy?.chains,
    ).toEqual([{ primaryModel: "primary", fallbackModels: ["backup"] }]);
  });

  it("does not send another connection's fallback chains with a new binding", async () => {
    const user = userEvent.setup();
    api.status.mockResolvedValue({
      ...initial,
      connections: [
        ...initial.connections,
        { ...initial.connections[0], id: "b", name: "Connection B" },
      ],
      clients: initial.clients.map((client) => ({
        ...client,
        modelFallbackPolicy: {
          enabled: true,
          chains: [{ primaryModel: "saved-model", fallbackModels: ["only-a"] }],
        },
      })),
    });
    render(<BusinessWorkspace />);
    await screen.findByDisplayValue("only-a");
    await user.click(screen.getByText("其他连接（1）"));
    await user.click(screen.getByRole("button", { name: "Connection B" }));
    expect(
      screen.getAllByRole("checkbox", { name: "启用模型降级" })[0],
    ).not.toBeChecked();
    await user.type(screen.getByLabelText("Claude Code模型"), "model-b");
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(api.activate.mock.calls[0][3]).toEqual([
      { appId: "claude", modelId: "model-b" },
    ]);
    await user.click(screen.getByRole("button", { name: "Connection A" }));
    expect(await screen.findByDisplayValue("only-a")).toBeInTheDocument();
  });

  it("does not copy a bound model into another connection", async () => {
    const user = userEvent.setup();
    api.status.mockResolvedValue({
      ...initial,
      connections: [
        ...initial.connections,
        { ...initial.connections[0], id: "b", name: "Connection B" },
      ],
    });
    render(<BusinessWorkspace />);
    const input = screen.getByLabelText("Claude Code模型");
    await waitFor(() => expect(input).toHaveValue("saved-model"));
    await user.click(screen.getByText("其他连接（1）"));
    await user.click(screen.getByRole("button", { name: "Connection B" }));
    expect(input).toHaveValue("");
    await user.click(screen.getByRole("button", { name: "Connection A" }));
    expect(input).toHaveValue("saved-model");
  });

  it("preserves an intentional empty draft when delayed model discovery completes", async () => {
    const user = userEvent.setup();
    let resolve!: (models: ModelDiscovery) => void;
    api.models.mockReturnValue(
      new Promise((done) => {
        resolve = done;
      }),
    );
    render(<BusinessWorkspace />);
    const input = screen.getByLabelText("Claude Code模型");
    await waitFor(() => expect(input).toHaveValue("saved-model"));
    await user.clear(input);
    await act(async () => resolve({ models: ["saved-model"], message: null }));
    expect(input).toHaveValue("");
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(api.activate).not.toHaveBeenCalled();
    expect(await screen.findByRole("alert")).toHaveTextContent("模型 ID");
  });

  it("keeps a typed draft when discovery and later refreshes complete", async () => {
    const user = userEvent.setup();
    let resolve!: (models: ModelDiscovery) => void;
    api.models.mockReturnValueOnce(
      new Promise((done) => {
        resolve = done;
      }),
    );
    render(<BusinessWorkspace />);
    const input = screen.getByLabelText("Claude Code模型");
    await waitFor(() => expect(input).toHaveValue("saved-model"));
    await user.clear(input);
    await user.type(input, "custom-model");
    await act(async () => resolve({ models: ["saved-model"], message: null }));
    await user.click(screen.getByRole("button", { name: "刷新模型列表" }));
    expect(input).toHaveValue("custom-model");
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(api.activate.mock.calls[0][3][0].modelId).toBe("custom-model");
    expect(input).toHaveValue("custom-model");
  });

  it("does not restore a cleared model or fallback preview on discovery refresh", async () => {
    const user = userEvent.setup();
    api.status.mockResolvedValue({
      ...initial,
      clients: initial.clients.map((client) => ({
        ...client,
        modelFallbackPolicy: {
          enabled: true,
          chains: [{ primaryModel: "saved-model", fallbackModels: ["backup"] }],
        },
      })),
    });
    api.models
      .mockResolvedValueOnce({ models: ["saved-model"], message: null })
      .mockResolvedValueOnce({
        models: ["saved-model", "other"],
        message: null,
      });
    render(<BusinessWorkspace />);
    const input = screen.getByLabelText("Claude Code模型");
    await waitFor(() => expect(input).toHaveValue("saved-model"));
    await user.clear(input);
    await user.click(screen.getByRole("button", { name: "刷新模型列表" }));
    expect(input).toHaveValue("");
    expect(screen.getAllByText("请先填写上方模型")).toHaveLength(1);
  });
});
