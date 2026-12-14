import { describe, expect, it, vi, beforeEach } from "vitest";
import { act, render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import { workspaceApi } from "@/lib/api/workspace";
import { ask, open } from "@tauri-apps/plugin-dialog";

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    status: vi.fn(),
    save: vi.fn(),
    models: vi.fn(),
    validate: vi.fn(),
    activate: vi.fn(),
    run: vi.fn(),
    cancel: vi.fn(),
    launch: vi.fn(),
    restore: vi.fn(),
    diagnostics: vi.fn(),
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn().mockResolvedValue("/tmp/project"),
  ask: vi.fn().mockResolvedValue(true),
}));

const api = vi.mocked(workspaceApi);
const status = {
  operationEpoch: 0,
  connections: [
    {
      id: "c1",
      name: "公司网关",
      baseUrl: "https://gw.example/v1",
      revision: 1,
      credentialConfigured: true,
      protocol: "messages" as const,
    },
  ],
  clients: ["claude", "codex", "claude-desktop"].map((appId) => ({
    appId: appId as any,
    installed: true,
    version: "1",
    state: "not_configured" as const,
    modelId: null,
    connectionId: null,
    appliedRevision: null,
    restoreOperationId: "workspace-0-binding",
    message: null,
    actions: [],
  })),
  runs: [],
};

beforeEach(() => {
  vi.clearAllMocks();
  api.status.mockResolvedValue(status);
  api.models.mockResolvedValue({
    models: ["company-model", "reasoning-model"],
    message: null,
  });
  api.validate.mockResolvedValue([]);
  api.activate.mockResolvedValue({
    operationId: "op",
    connectionId: "c1",
    revision: 1,
    state: "completed",
    items: [],
  });
});

describe("BusinessWorkspace", () => {
  it("groups check and apply actions in the persistent workspace action region", async () => {
    render(<BusinessWorkspace />);
    await screen.findByText("公司网关");
    const actions = within(screen.getByRole("region", { name: "工作台操作" }));
    expect(actions.getByRole("button", { name: "检查并应用" })).toBeEnabled();
    expect(actions.getByRole("button", { name: "仅验证" })).toBeEnabled();
    expect(screen.getAllByRole("button", { name: "检查并应用" })).toHaveLength(
      1,
    );
  });

  it("does not advertise readiness after a failed recheck of unchanged existing bindings", async () => {
    const user = userEvent.setup();
    const configured = {
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        state: "configured" as const,
        modelId: "company-model",
        connectionId: "c1",
        appliedRevision: 1,
      })),
    };
    api.status.mockResolvedValue(configured);
    api.activate.mockImplementation(async (operationId) => ({
      operationId,
      connectionId: "c1",
      revision: 1,
      state: "completed",
      items: [
        {
          appId: "codex",
          state: "failed",
          code: "TIMEOUT",
          message: "timeout",
        },
      ],
    }));
    render(<BusinessWorkspace />);
    await screen.findByRole("button", { name: "打开客户端" });
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    await screen.findByRole("button", { name: "仅重试失败项" });
    expect(
      screen.queryByRole("button", { name: "打开客户端" }),
    ).not.toBeInTheDocument();
    expect(api.launch).not.toHaveBeenCalled();
  });

  it("guides check/apply then explicit launch, and returns to apply when a draft changes", async () => {
    const user = userEvent.setup();
    const configured = {
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        state: "restart_required" as const,
        modelId: "company-model",
        connectionId: "c1",
        appliedRevision: 1,
      })),
    };
    api.status.mockResolvedValueOnce(status).mockResolvedValue(configured);
    api.activate.mockResolvedValue({
      operationId: "op",
      connectionId: "c1",
      revision: 1,
      state: "completed",
      items: status.clients.map((client) => ({
        appId: client.appId,
        state: "succeeded",
        code: "APPLIED",
        message: "saved",
      })),
    });
    render(<BusinessWorkspace />);
    await screen.findByText("公司网关");
    expect(
      screen.queryByRole("button", { name: "打开客户端" }),
    ).not.toBeInTheDocument();
    for (const name of ["Claude Code", "Codex", "Claude Desktop"])
      await user.type(screen.getByLabelText(`${name}模型`), "company-model");
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(
      await screen.findByRole("button", { name: "打开客户端" }),
    ).toBeEnabled();
    expect(api.validate).not.toHaveBeenCalled();
    expect(api.launch).not.toHaveBeenCalled();
    expect(api.activate).toHaveBeenCalledTimes(1);
    await user.type(screen.getByLabelText("Codex模型"), "-changed");
    expect(
      screen.queryByRole("button", { name: "打开客户端" }),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeEnabled();
  });

  it("locks stale client actions after an applied configuration cannot synchronize, and recovers by reading status", async () => {
    const user = userEvent.setup();
    api.activate.mockImplementation(async (operationId) => ({
      operationId,
      connectionId: "c1",
      revision: 1,
      state: "completed",
      items: [
        {
          appId: "codex",
          state: "succeeded",
          code: "APPLIED",
          message: "saved",
        },
      ],
    }));
    api.status
      .mockResolvedValueOnce(status)
      .mockRejectedValueOnce(new Error("status offline"))
      .mockResolvedValue({
        ...status,
        clients: status.clients.map((client) => ({
          ...client,
          state: "restart_required" as const,
        })),
      });
    render(<BusinessWorkspace />);
    await screen.findByText("公司网关");
    for (const name of ["Claude Code", "Codex", "Claude Desktop"])
      await user.type(screen.getByLabelText(`${name}模型`), "company-model");
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "配置已提交；状态同步失败：status offline",
    );
    expect(
      screen.queryByText("配置已应用；请按需手动打开客户端。"),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "打开 Codex" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "重新读取状态" }));
    expect(
      await screen.findByRole("button", { name: "重启 Codex" }),
    ).toBeEnabled();
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeEnabled();
    expect(api.activate).toHaveBeenCalledTimes(1);
  });

  it("clears completed restore feedback and blocks stale actions until status is read again", async () => {
    const user = userEvent.setup();
    const configured = {
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        state: "configured" as const,
        appliedRevision: 1,
      })),
    };
    api.status
      .mockResolvedValueOnce(configured)
      .mockRejectedValueOnce(new Error("restore status offline"))
      .mockResolvedValue(status);
    api.restore.mockResolvedValue(status.clients[1]);
    render(<BusinessWorkspace />);
    await screen.findByText("公司网关");
    await user.click(
      screen.getAllByRole("button", { name: "恢复之前配置" })[1],
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "恢复已提交；状态同步失败：restore status offline",
    );
    expect(screen.queryByText("Codex 已恢复之前配置")).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "打开 Codex" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "新建连接" })).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "重新读取状态" }));
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "新建连接" })).toBeEnabled(),
    );
    expect(api.restore).toHaveBeenCalledTimes(1);
  });

  it("stops a batch launch when the first client's status cannot synchronize", async () => {
    const user = userEvent.setup();
    api.status
      .mockResolvedValueOnce({
        ...status,
        clients: status.clients.map((client) => ({
          ...client,
          state: "configured" as const,
        })),
      })
      .mockRejectedValue(new Error("batch status offline"));
    api.launch.mockResolvedValue({
      appId: "claude",
      launched: true,
      message: "requested",
    });
    render(<BusinessWorkspace />);
    await screen.findByText("公司网关");
    await user.click(
      screen.getByRole("button", { name: "打开所选已配置应用" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "batch status offline",
    );
    expect(api.launch).toHaveBeenCalledTimes(1);
    expect(
      screen.getByRole("button", { name: "打开所选已配置应用" }),
    ).toBeDisabled();
  });

  it("locks connection edits while a selected validation is in flight", async () => {
    const user = userEvent.setup();
    api.validate.mockReturnValue(new Promise(() => {}));
    render(<BusinessWorkspace />);
    await screen.findByText("公司网关");
    for (const name of ["Claude Code", "Codex", "Claude Desktop"])
      await user.type(screen.getByLabelText(`${name}模型`), "company-model");
    await user.click(screen.getByRole("button", { name: "仅验证" }));
    expect(api.validate).toHaveBeenCalledTimes(1);
    expect(screen.getByRole("button", { name: "新建连接" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "编辑连接" })).toBeDisabled();
  });

  it("does not validate or apply the previous connection while an editor draft is visible", async () => {
    const user = userEvent.setup();
    render(<BusinessWorkspace />);
    await screen.findByText("公司网关");
    await user.click(screen.getByRole("button", { name: "编辑连接" }));
    await user.type(screen.getByLabelText("服务地址"), "/another-endpoint");
    expect(screen.getByRole("button", { name: "仅验证" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "刷新模型列表" })).toBeDisabled();
    expect(api.validate).not.toHaveBeenCalled();
    expect(api.activate).not.toHaveBeenCalled();
  });

  it("clears the running validation feedback after a failed validation", async () => {
    const user = userEvent.setup();
    api.validate.mockRejectedValue(new Error("probe timed out"));
    render(<BusinessWorkspace />);
    await screen.findByText("公司网关");
    for (const name of ["Claude Code", "Codex", "Claude Desktop"])
      await user.type(screen.getByLabelText(`${name}模型`), "company-model");
    await user.click(screen.getByRole("button", { name: "仅验证" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "probe timed out",
    );
    expect(
      screen.queryByText("正在按客户端发送有限验证请求…"),
    ).not.toBeInTheDocument();
    expect(screen.getByRole("button", { name: "仅验证" })).toBeEnabled();
  });

  it("opens selected newly applied clients that require a restart", async () => {
    const user = userEvent.setup();
    api.status.mockResolvedValue({
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        installed: client.appId === "codex",
        state: client.appId === "codex" ? "restart_required" : "not_installed",
      })),
    });
    api.launch.mockResolvedValue({
      appId: "codex",
      launched: true,
      message: "submitted",
    });
    render(<BusinessWorkspace />);
    const launch = await screen.findByRole("button", {
      name: "打开所选已配置应用",
    });
    await waitFor(() => expect(launch).toBeEnabled());
    await user.click(launch);
    await waitFor(() =>
      expect(api.launch).toHaveBeenCalledWith("codex", null, true),
    );
    expect(api.launch).toHaveBeenCalledTimes(1);
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it("preserves launch and synchronization errors while allowing status recovery instead of stale actions", async () => {
    const user = userEvent.setup();
    api.status
      .mockResolvedValueOnce(status)
      .mockRejectedValue(new Error("status unavailable"));
    api.launch.mockRejectedValue(new Error("launch refused"));
    render(<BusinessWorkspace />);
    await user.click(
      await screen.findByRole("button", { name: "打开 Claude Desktop" }),
    );
    const alert = await screen.findByRole("alert");
    expect(alert).toHaveTextContent("launch refused");
    expect(alert).toHaveTextContent("状态同步失败：status unavailable");
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "重新读取状态" })).toBeEnabled();
    expect(screen.queryByText(/启动请求已提交/)).not.toBeInTheDocument();
    expect(screen.queryByText(/请勿重复启动/)).not.toBeInTheDocument();
  });

  it("keeps submitted feedback when post-launch synchronization fails", async () => {
    const user = userEvent.setup();
    const restarting = {
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        state: "restart_required" as const,
      })),
    };
    api.status
      .mockResolvedValueOnce(restarting)
      .mockRejectedValue(new Error("status unavailable"));
    api.launch.mockResolvedValue({
      appId: "claude-desktop",
      launched: true,
      message: "requested",
    });
    render(<BusinessWorkspace />);
    await user.click(
      await screen.findByRole("button", { name: "重启 Claude Desktop" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "状态同步失败：status unavailable",
    );
    expect(screen.getByRole("status")).toHaveTextContent(
      "启动请求已提交（不代表模型回答成功）：requested",
    );
    expect(screen.getByText(/请勿重复启动/)).toBeInTheDocument();
    expect(
      screen.getByRole("button", { name: "重启 Claude Desktop" }),
    ).toBeDisabled();
    expect(screen.getByRole("button", { name: "重新读取状态" })).toBeEnabled();
    expect(api.status).toHaveBeenCalledTimes(2);
  });

  it("recovers a submitted CLI session by reading status without creating another session", async () => {
    const user = userEvent.setup();
    api.status
      .mockResolvedValueOnce(status)
      .mockRejectedValueOnce(new Error("CLI status unavailable"))
      .mockResolvedValue(status);
    api.launch.mockResolvedValue({
      appId: "claude",
      launched: true,
      message: "已提交新项目会话",
    });
    render(<BusinessWorkspace />);
    const launch = await screen.findByRole("button", {
      name: "打开 Claude Code",
    });
    await user.click(launch);
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "CLI status unavailable",
    );
    expect(screen.getByRole("status")).toHaveTextContent("已提交新项目会话");
    expect(screen.getByText(/请勿重复启动/)).toBeInTheDocument();
    expect(launch).toBeDisabled();
    await user.click(screen.getByRole("button", { name: "重新读取状态" }));
    await waitFor(() => expect(launch).toBeEnabled());
    expect(screen.queryByRole("alert")).not.toBeInTheDocument();
    expect(api.status).toHaveBeenCalledTimes(3);
    expect(api.launch).toHaveBeenCalledTimes(1);
    expect(open).toHaveBeenCalledTimes(1);
  });

  it("preserves both submitted outcomes and stops a launch batch at the first failed status read", async () => {
    const user = userEvent.setup();
    const configured = {
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        state: "configured" as const,
        modelId: "company-model",
        connectionId: "c1",
        appliedRevision: 1,
      })),
    };
    api.status
      .mockResolvedValueOnce(configured)
      .mockResolvedValueOnce(configured)
      .mockRejectedValueOnce(new Error("Batch status unavailable"))
      .mockResolvedValue(configured);
    api.launch.mockImplementation(async (appId) => ({
      appId,
      launched: true,
      message: `submitted ${appId}`,
    }));
    render(<BusinessWorkspace />);
    await user.click(await screen.findByRole("button", { name: "打开客户端" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "Batch status unavailable",
    );
    expect(screen.getByText(/submitted claude/)).toHaveTextContent(
      "submitted codex",
    );
    expect(screen.getByText(/请勿重复启动/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "重新读取状态" }));
    await screen.findByRole("button", { name: "打开客户端" });
    expect(api.launch.mock.calls.map(([id]) => id)).toEqual([
      "claude",
      "codex",
    ]);
  });

  it("keeps manual exit guidance without claiming a submitted launch on a failed status read", async () => {
    api.status
      .mockResolvedValueOnce(status)
      .mockRejectedValue(new Error("sync failed"));
    api.launch.mockResolvedValue({
      appId: "codex",
      launched: false,
      message: "请先手动退出",
    });
    render(<BusinessWorkspace />);
    await userEvent.click(
      await screen.findByRole("button", { name: "打开 Codex" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent("sync failed");
    expect(screen.getByRole("status")).toHaveTextContent("请先手动退出");
    expect(
      screen.queryByText(/启动请求已提交|请勿重复启动/),
    ).not.toBeInTheDocument();
  });

  it("opens a new CLI session to load configuration while preserving existing sessions", async () => {
    const user = userEvent.setup();
    api.status.mockResolvedValue({
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        state: "restart_required",
      })),
    });
    api.launch.mockResolvedValue({
      appId: "claude",
      launched: true,
      message: "已提交新项目会话，已有会话会保留",
    });
    render(<BusinessWorkspace />);
    await user.click(
      await screen.findByRole("button", { name: "打开新会话 Claude Code" }),
    );
    expect(api.launch).toHaveBeenCalledWith("claude", "/tmp/project", true);
    expect(await screen.findByText(/已有会话会保留/)).toBeInTheDocument();
  });

  it("refreshes backend status after a restart request without assigning a local success state", async () => {
    const user = userEvent.setup();
    const restarting = {
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        state: "restart_required" as const,
      })),
    };
    const refreshed = {
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        state: "configured" as const,
      })),
    };
    api.status.mockResolvedValueOnce(restarting).mockResolvedValue(refreshed);
    api.launch.mockResolvedValue({
      appId: "claude-desktop",
      launched: true,
      message: "restart requested",
    });
    render(<BusinessWorkspace />);
    await user.click(
      await screen.findByRole("button", { name: "重启 Claude Desktop" }),
    );
    await waitFor(() => expect(api.status).toHaveBeenCalledTimes(2));
    expect(api.launch).toHaveBeenCalledWith("claude-desktop", null, true);
    expect(
      screen.getByRole("button", { name: "打开 Claude Desktop" }),
    ).toBeInTheDocument();
    expect(screen.getByRole("status")).toHaveTextContent("启动请求已提交");
  });

  it("keeps backend restart-required status after a declined restart and shows manual guidance", async () => {
    const user = userEvent.setup();
    api.status.mockResolvedValue({
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        state: "restart_required",
      })),
    });
    api.launch.mockResolvedValue({
      appId: "claude-desktop",
      launched: false,
      message: "请保存并手动退出客户端后重试",
    });
    render(<BusinessWorkspace />);
    await user.click(
      await screen.findByRole("button", { name: "重启 Claude Desktop" }),
    );
    await waitFor(() => expect(api.status).toHaveBeenCalledTimes(2));
    expect(screen.getByRole("status")).toHaveTextContent(
      "请保存并手动退出客户端后重试",
    );
    expect(screen.getByRole("status")).not.toHaveTextContent("启动请求已提交");
    expect(
      screen.getByRole("button", { name: "重启 Claude Desktop" }),
    ).toBeInTheDocument();
  });

  it("clears previous launch feedback and refreshes status when the next launch throws", async () => {
    const user = userEvent.setup();
    api.launch
      .mockResolvedValueOnce({
        appId: "codex",
        launched: true,
        message: "first requested",
      })
      .mockRejectedValueOnce(new Error("restart refused"));
    render(<BusinessWorkspace />);
    await user.click(await screen.findByRole("button", { name: "打开 Codex" }));
    expect(await screen.findByText(/first requested/)).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "打开 Claude Desktop" }),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "restart refused",
    );
    expect(screen.queryByText(/first requested/)).not.toBeInTheDocument();
    await waitFor(() => expect(api.status).toHaveBeenCalledTimes(3));
  });

  it("explains saving work before restart and prevents configuration changes while restart is pending", async () => {
    const user = userEvent.setup();
    let resolve!: (value: {
      appId: "claude-desktop";
      launched: boolean;
      message: string;
    }) => void;
    api.status.mockResolvedValue({
      ...status,
      clients: status.clients.map((client) => ({
        ...client,
        state: "restart_required",
      })),
    });
    api.launch.mockReturnValue(
      new Promise((done) => {
        resolve = done;
      }),
    );
    render(<BusinessWorkspace />);
    expect(await screen.findByText(/重启前请先保存/)).toBeInTheDocument();
    await user.click(
      screen.getByRole("button", { name: "重启 Claude Desktop" }),
    );
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeDisabled();
    expect(screen.getByRole("button", { name: "仅验证" })).toBeDisabled();
    await act(async () =>
      resolve({
        appId: "claude-desktop",
        launched: true,
        message: "requested",
      }),
    );
    await waitFor(() =>
      expect(screen.getByRole("button", { name: "检查并应用" })).toBeEnabled(),
    );
  });

  it("restores persisted client models after startup", async () => {
    api.status.mockResolvedValue({
      ...status,
      clients: status.clients.map((client) =>
        client.appId === "codex"
          ? {
              ...client,
              state: "configured" as const,
              modelId: "company-model",
            }
          : client,
      ),
    });
    render(<BusinessWorkspace />);
    await screen.findByLabelText("Codex模型");
    await waitFor(() =>
      expect(screen.getByLabelText("Codex模型")).toHaveValue("company-model"),
    );
  });
  it("keeps the workspace as the only visible entry even with a legacy callback", async () => {
    const onAdvanced = vi.fn();
    render(<BusinessWorkspace onAdvanced={onAdvanced} />);
    await screen.findByText("公司网关");
    expect(
      screen.queryByRole("button", { name: /高级配置|高级设置/ }),
    ).not.toBeInTheDocument();
    expect(onAdvanced).not.toHaveBeenCalled();
  });
  it.each([["claude"], ["codex"], ["claude-desktop"]])(
    "renders selectable %s client",
    async (app) => {
      render(<BusinessWorkspace onAdvanced={vi.fn()} />);
      expect(
        await screen.findByText(
          app === "claude-desktop"
            ? "Claude Desktop"
            : app === "claude"
              ? "Claude Code"
              : "Codex",
        ),
      ).toBeInTheDocument();
    },
  );
  it("saves a connection without reading the secret back and supports manual model fallback", async () => {
    const user = userEvent.setup();
    api.save.mockResolvedValue({ ...status.connections[0], revision: 2 });
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("公司网关");
    await user.click(screen.getByRole("button", { name: /编辑连接/ }));
    await user.clear(screen.getByLabelText("访问密钥"));
    await user.type(screen.getByLabelText("访问密钥"), "new-secret");
    await user.click(screen.getByRole("button", { name: "保存连接" }));
    await waitFor(() =>
      expect(api.save).toHaveBeenCalledWith(
        expect.objectContaining({ id: "c1", apiKey: "new-secret" }),
        1,
      ),
    );
    expect(screen.queryByText("new-secret")).not.toBeInTheDocument();
  });
  it("keeps model choices independent, retries failed rows only, and opens CLI project picker", async () => {
    const user = userEvent.setup();
    api.activate.mockImplementation(async (operationId) => ({
      operationId,
      connectionId: "c1",
      revision: 1,
      state: "needs_recovery",
      items: [
        { appId: "claude", state: "succeeded", code: "APPLIED", message: "ok" },
        {
          appId: "codex",
          state: "failed",
          code: "CLIENT_NOT_INSTALLED",
          message: "not installed",
        },
      ],
    }));
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("公司网关");
    const modelInputs = [
      screen.getByLabelText("Claude Code模型"),
      screen.getByLabelText("Codex模型"),
    ];
    await user.type(modelInputs[0], "company-model");
    await user.type(modelInputs[1], "reasoning-model");
    await user.click(screen.getByRole("checkbox", { name: "Claude Desktop" }));
    expect(modelInputs[0]).toHaveValue("company-model");
    expect(modelInputs[1]).toHaveValue("reasoning-model");
    await user.click(screen.getByRole("button", { name: /检查并应用/ }));
    await waitFor(() =>
      expect(
        screen.getByRole("button", { name: /仅重试失败项/ }),
      ).toBeInTheDocument(),
    );
    await user.click(screen.getByRole("button", { name: /打开 Claude Code/ }));
    await waitFor(() =>
      expect(api.launch).toHaveBeenCalledWith("claude", "/tmp/project", false),
    );
  });
  it("shows persistent diagnostics and allows cancellation", async () => {
    const user = userEvent.setup();
    api.diagnostics.mockResolvedValue('{"connectionCount":1}');
    api.cancel.mockResolvedValue({
      operationId: "op",
      connectionId: "c1",
      revision: 1,
      state: "cancelled",
      items: [],
    });
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("公司网关");
    await user.click(screen.getByRole("button", { name: "诊断" }));
    expect(await screen.findByText(/connectionCount/)).toBeInTheDocument();
    expect(
      screen.getByRole("dialog", { name: "工作台诊断信息" }),
    ).toHaveFocus();
    await user.click(screen.getByRole("button", { name: "关闭诊断" }));
    expect(screen.queryByText(/connectionCount/)).not.toBeInTheDocument();
  });
  it.each([1, 2, 3, 4, 5, 6, 7])(
    "applies exactly the selected client combination %i",
    async (mask) => {
      const user = userEvent.setup();
      render(<BusinessWorkspace onAdvanced={vi.fn()} />);
      await screen.findByText("公司网关");
      const ids = ["claude", "codex", "claude-desktop"];
      const names = ["Claude Code", "Codex", "Claude Desktop"];
      for (let i = 0; i < 3; i++) {
        if (!(mask & (1 << i)))
          await user.click(screen.getByRole("checkbox", { name: names[i] }));
        await user.type(
          screen.getByLabelText(`${names[i]}模型`),
          `manual-${i}`,
        );
      }
      await user.click(screen.getByRole("button", { name: /检查并应用/ }));
      await waitFor(() =>
        expect(api.activate).toHaveBeenCalledWith(
          expect.any(String),
          "c1",
          1,
          ids.flatMap((appId, i) =>
            mask & (1 << i) ? [{ appId, modelId: `manual-${i}` }] : [],
          ),
        ),
      );
      expect(api.validate).not.toHaveBeenCalled();
      expect(api.launch).not.toHaveBeenCalled();
    },
  );
  it("creates a first connection with a default name and clears key from editor", async () => {
    api.status.mockResolvedValue({
      ...status,
      connections: [],
    });
    api.save.mockResolvedValue(status.connections[0]);
    const user = userEvent.setup();
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText(/还没有连接/);
    await user.type(screen.getByLabelText("服务地址"), "https://gw.example/v1");
    await user.type(screen.getByLabelText("访问密钥"), "fake-secret");
    await user.click(screen.getByRole("button", { name: "保存连接" }));
    await waitFor(() =>
      expect(api.save).toHaveBeenCalledWith(
        {
          name: "公司连接",
          baseUrl: "https://gw.example/v1",
          apiKey: "fake-secret",
          protocol: "messages",
        },
        null,
      ),
    );
    expect(screen.queryByDisplayValue("fake-secret")).not.toBeInTheDocument();
  });
  it("retains the existing credential on empty edit and invalidates validation on model/revision change", async () => {
    const user = userEvent.setup();
    api.validate.mockResolvedValue([
      {
        appId: "claude",
        modelId: "m",
        revision: 1,
        valid: true,
        code: "VALID",
        message: "actual checked response",
        checkedAt: "now",
      },
    ]);
    api.save.mockResolvedValue({ ...status.connections[0], revision: 2 });
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("公司网关");
    await user.type(screen.getByLabelText("Claude Code模型"), "m");
    for (const name of ["Codex", "Claude Desktop"])
      await user.click(screen.getByRole("checkbox", { name }));
    await user.click(screen.getByRole("button", { name: "仅验证" }));
    expect(
      await screen.findByText(/actual checked response/),
    ).toBeInTheDocument();
    await user.type(screen.getByLabelText("Claude Code模型"), "2");
    expect(
      screen.queryByText(/actual checked response/),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: /编辑连接/ }));
    expect(screen.getByLabelText("访问密钥")).toHaveValue("");
    await user.click(screen.getByRole("button", { name: "保存连接" }));
    await waitFor(() =>
      expect(api.save).toHaveBeenCalledWith(
        expect.objectContaining({ id: "c1", apiKey: undefined }),
        1,
      ),
    );
    expect(api.activate).not.toHaveBeenCalled();
  });
  it("keeps model-list failure separate from manual validation and displays persistent errors", async () => {
    const user = userEvent.setup();
    api.models.mockRejectedValue(new Error("models offline"));
    api.validate.mockRejectedValue(new Error("NETWORK_UNREACHABLE"));
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("公司网关");
    expect(
      (await screen.findAllByText(/models offline/)).length,
    ).toBeGreaterThan(0);
    await user.type(screen.getByLabelText("Claude Code模型"), "manual-m");
    for (const name of ["Codex", "Claude Desktop"])
      await user.click(screen.getByRole("checkbox", { name }));
    await user.click(screen.getByRole("button", { name: "仅验证" }));
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "NETWORK_UNREACHABLE",
    );
    await user.click(screen.getByRole("checkbox", { name: "Codex" }));
    expect(screen.getByRole("alert")).toHaveTextContent("NETWORK_UNREACHABLE");
  });
  it("retries only failed original selections with a fresh operation ID", async () => {
    const user = userEvent.setup();
    api.activate.mockImplementation(async (operationId) => ({
      operationId,
      connectionId: "c1",
      revision: 1,
      state: "needs_recovery",
      items: [
        {
          appId: "claude",
          state: "succeeded",
          code: "APPLIED",
          message: "applied",
        },
        {
          appId: "codex",
          state: "failed",
          code: "FAIL",
          message: "codex failed",
        },
        {
          appId: "claude-desktop",
          state: "cancelled",
          code: "CANCEL",
          message: "cancelled",
        },
      ],
    }));
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("公司网关");
    for (const name of ["Claude Code", "Codex", "Claude Desktop"])
      await user.type(screen.getByLabelText(`${name}模型`), `m-${name}`);
    await user.click(screen.getByRole("button", { name: /检查并应用/ }));
    await screen.findByText(/codex failed/);
    await user.click(screen.getByRole("checkbox", { name: "Codex" }));
    await user.click(screen.getByRole("button", { name: /仅重试失败项/ }));
    await waitFor(() => expect(api.activate).toHaveBeenCalledTimes(2));
    expect(api.activate.mock.calls[1][3]).toEqual([
      { appId: "codex", modelId: "m-Codex" },
    ]);
    expect(api.activate.mock.calls[0][0]).not.toEqual(
      api.activate.mock.calls[1][0],
    );
  });
  it("exposes cancellable pending activation and reconciles the eventual backend run", async () => {
    let resolve!: (v: any) => void;
    const user = userEvent.setup();
    api.activate.mockReturnValue(
      new Promise((r) => {
        resolve = r;
      }),
    );
    api.cancel.mockResolvedValue(null);
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("公司网关");
    await user.type(screen.getByLabelText("Claude Code模型"), "m");
    for (const name of ["Codex", "Claude Desktop"])
      await user.click(screen.getByRole("checkbox", { name }));
    await user.click(screen.getByRole("button", { name: /检查并应用/ }));
    await user.click(screen.getByRole("button", { name: "取消操作" }));
    expect(api.cancel).toHaveBeenCalledWith(api.activate.mock.calls[0][0]);
    expect(screen.getByRole("status")).toHaveTextContent("未确认取消");
    await act(async () =>
      resolve({
        operationId: api.activate.mock.calls[0][0],
        connectionId: "c1",
        revision: 1,
        state: "cancelled",
        items: [
          {
            appId: "claude",
            state: "cancelled",
            code: "CANCELLED",
            message: "backend cancelled",
          },
        ],
      }),
    );
    expect(await screen.findByText(/backend cancelled/)).toBeInTheDocument();
  });
  it("uses applied revision to restore, shows launch failure, and never auto-opens restart-required clients", async () => {
    const user = userEvent.setup();
    api.status.mockResolvedValue({
      ...status,
      clients: status.clients.map((c) => ({
        ...c,
        state: "restart_required",
        appliedRevision: 3,
      })),
    });
    api.restore.mockRejectedValue(
      new Error("configuration changed externally"),
    );
    api.launch.mockResolvedValue({
      appId: "claude-desktop",
      launched: false,
      message: "Desktop unavailable",
    });
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await screen.findByText("公司网关");
    expect(api.launch).not.toHaveBeenCalled();
    await user.click(
      screen.getAllByRole("button", { name: "恢复之前配置" })[0],
    );
    await waitFor(() =>
      expect(api.restore).toHaveBeenCalledWith(
        "claude",
        3,
        "workspace-0-binding",
      ),
    );
    expect(await screen.findByRole("alert")).toHaveTextContent("externally");
    await user.click(
      screen.getByRole("button", { name: "重启 Claude Desktop" }),
    );
    expect(await screen.findByText("Desktop unavailable")).toBeInTheDocument();
    expect(api.launch).toHaveBeenCalledWith("claude-desktop", null, true);
    vi.mocked(open).mockResolvedValueOnce(null);
    await user.click(
      screen.getByRole("button", { name: "打开新会话 Claude Code" }),
    );
    expect(api.launch).toHaveBeenCalledTimes(1);
  });
});
