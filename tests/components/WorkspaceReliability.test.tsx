import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import { workspaceApi } from "@/lib/api/workspace";
vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    status: vi.fn(),
    models: vi.fn(),
    activate: vi.fn(),
    validate: vi.fn(),
    restore: vi.fn(),
    run: vi.fn(),
    cancel: vi.fn(),
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
const api = vi.mocked(workspaceApi);
beforeEach(() => {
  vi.clearAllMocks();
  api.status.mockResolvedValue({
    operationEpoch: 0,
    connections: [
      {
        id: "c",
        name: "Fixture",
        baseUrl: "https://example.invalid",
        revision: 1,
        credentialConfigured: true,
        protocol: "messages",
      },
    ],
    clients: [],
    runs: [],
  });
  api.models.mockResolvedValue({ models: [], message: null });
  api.validate.mockResolvedValue([]);
  api.run.mockResolvedValue(null);
  api.activate.mockResolvedValue({
    operationId: "op",
    connectionId: "c",
    revision: 1,
    state: "completed",
    items: [],
  });
});
describe("workspace reliability", () => {
  const startActivation = async () => {
    const user = userEvent.setup();
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("Fixture");
    for (const name of ["Claude Code", "Codex", "Claude Desktop"])
      await user.type(screen.getByLabelText(`${name}模型`), "model");
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
  };

  it("clears a rejected activation after the backend confirms no run exists", async () => {
    api.activate.mockRejectedValue(new Error("OPERATION_EXPIRED"));
    await startActivation();
    await waitFor(() =>
      expect(api.run).toHaveBeenCalledWith(api.activate.mock.calls[0][0]),
    );
    await waitFor(() =>
      expect(
        screen.queryByRole("button", { name: "取消操作" }),
      ).not.toBeInTheDocument(),
    );
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeEnabled();
    expect(screen.getByRole("alert")).toHaveTextContent("OPERATION_EXPIRED");
  });

  it("retains a running backend operation after a lost activation response and prevents duplicate apply", async () => {
    api.activate.mockRejectedValue(new Error("IPC response lost"));
    api.run.mockImplementation(async (operationId) => ({
      operationId,
      connectionId: "c",
      revision: 1,
      state: "running",
      items: [],
    }));
    await startActivation();
    await waitFor(() =>
      expect(api.run).toHaveBeenCalledWith(api.activate.mock.calls[0][0]),
    );
    expect(
      screen.getByRole("button", { name: "取消操作" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeDisabled();
    expect(api.activate).toHaveBeenCalledTimes(1);
  });

  it("keeps uncertain activation locked until polling confirms completion", async () => {
    api.activate.mockRejectedValue(new Error("IPC response lost"));
    api.run.mockRejectedValueOnce(new Error("journal unavailable"));
    api.run.mockImplementation(async (operationId) => ({
      operationId,
      connectionId: "c",
      revision: 1,
      state: "completed",
      items: [
        {
          appId: "claude",
          state: "succeeded",
          code: "APPLIED",
          message: "journal confirmed",
        },
      ],
    }));
    await startActivation();
    await waitFor(() => expect(api.run).toHaveBeenCalledTimes(1));
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeDisabled();
    expect(
      await screen.findByText(/journal confirmed/, {}, { timeout: 2500 }),
    ).toBeInTheDocument();
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeEnabled();
    expect(api.activate).toHaveBeenCalledTimes(1);
  });

  it.each(["仅验证", "检查并应用"])(
    "rejects checked empty models before %s",
    async (action) => {
      const user = userEvent.setup();
      render(<BusinessWorkspace onAdvanced={vi.fn()} />);
      await screen.findByText("Fixture");
      await user.type(screen.getByLabelText("Claude Code模型"), "model");
      await user.click(screen.getByRole("button", { name: action }));
      expect(await screen.findByRole("alert")).toHaveTextContent("模型 ID");
      expect(api.validate).not.toHaveBeenCalled();
      expect(api.activate).not.toHaveBeenCalled();
    },
  );
  it("starts only installed clients selected and disables actions for missing clients", async () => {
    api.status.mockResolvedValue({
      operationEpoch: 0,
      connections: [
        {
          id: "c",
          name: "Fixture",
          baseUrl: "https://example.invalid",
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
          state: "not_configured",
          modelId: null,
          connectionId: null,
          appliedRevision: null,
          message: null,
          actions: [],
        },
        {
          appId: "codex",
          installed: false,
          version: null,
          state: "not_installed",
          modelId: null,
          connectionId: null,
          appliedRevision: null,
          message: null,
          actions: [],
        },
        {
          appId: "claude-desktop",
          installed: false,
          version: null,
          state: "not_installed",
          modelId: null,
          connectionId: null,
          appliedRevision: null,
          message: null,
          actions: [],
        },
      ],
      runs: [],
    });
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("Fixture");
    expect(screen.getByRole("checkbox", { name: "Claude Code" })).toBeChecked();
    expect(screen.getByRole("checkbox", { name: "Codex" })).not.toBeChecked();
    expect(screen.getByRole("button", { name: "打开 Codex" })).toBeDisabled();
  });
  it("allows restoring an interrupted first activation using backend actions", async () => {
    const user = userEvent.setup();
    api.status.mockResolvedValue({
      operationEpoch: 0,
      connections: [],
      runs: [],
      clients: [
        {
          appId: "claude",
          installed: true,
          version: null,
          state: "needs_repair",
          modelId: null,
          connectionId: null,
          appliedRevision: null,
          restoreOperationId: "workspace-0-interrupted",
          message: "interrupted",
          actions: ["restore"],
        },
      ],
    });
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("interrupted");
    const button = screen.getAllByRole("button", { name: "恢复之前配置" })[0];
    expect(button).toBeEnabled();
    await user.click(button);
    expect(api.restore).toHaveBeenCalledWith(
      "claude",
      0,
      "workspace-0-interrupted",
    );
  });
  it("continues activation and releases busy when browser storage rejects a write", async () => {
    const user = userEvent.setup();
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("Fixture");
    for (const name of ["Claude Code", "Codex", "Claude Desktop"])
      await user.type(screen.getByLabelText(`${name}模型`), "model");
    const spy = vi.spyOn(localStorage, "setItem").mockImplementation(() => {
      throw new Error("quota denied");
    });
    try {
      await user.click(screen.getByRole("button", { name: "检查并应用" }));
      await waitFor(() => expect(api.activate).toHaveBeenCalledTimes(1));
      expect(api.activate.mock.calls[0][0]).toMatch(/^workspace-0-[0-9a-f-]+$/);
      await waitFor(() =>
        expect(
          screen.getByRole("button", { name: "检查并应用" }),
        ).toBeEnabled(),
      );
    } finally {
      spy.mockRestore();
    }
  });
});
