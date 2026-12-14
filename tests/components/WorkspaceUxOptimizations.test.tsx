import { beforeEach, describe, expect, it, vi } from "vitest";
import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
  within,
} from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { readFileSync } from "node:fs";
import path from "node:path";
import { ThemeProvider } from "@/components/theme-provider";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import { workspaceApi, type WorkspaceStatus } from "@/lib/api/workspace";
import { copyText } from "@/lib/clipboard";
import { open } from "@tauri-apps/plugin-dialog";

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
    reliability: vi.fn().mockResolvedValue({ records: [], events: [] }),
  },
}));

vi.mock("@/lib/clipboard", () => ({
  copyText: vi.fn().mockResolvedValue(undefined),
}));

vi.mock("@/lib/api/settings", () => ({
  settingsApi: {
    get: vi.fn().mockResolvedValue({
      minimizeToTrayOnClose: true,
      silentStartup: false,
    }),
    save: vi.fn().mockResolvedValue(true),
    getAutoLaunchStatus: vi.fn().mockResolvedValue(false),
    setAutoLaunch: vi.fn().mockResolvedValue(true),
    openAppConfigFolder: vi.fn().mockResolvedValue(undefined),
  },
}));

vi.mock("@tauri-apps/plugin-dialog", () => ({
  open: vi.fn().mockResolvedValue("C:\\Projects\\demo"),
  ask: vi.fn().mockResolvedValue(true),
}));

const api = vi.mocked(workspaceApi);

const baseStatus: WorkspaceStatus = {
  operationEpoch: 0,
  connections: [
    {
      id: "c1",
      name: "企业网关",
      baseUrl: "https://gw.company.example/v1",
      revision: 1,
      credentialConfigured: true,
      protocol: "messages",
    },
  ],
  clients: [
    {
      appId: "claude",
      installed: true,
      version: "1.0.0",
      state: "configured",
      modelId: "claude-sonnet-4-5",
      connectionId: "c1",
      appliedRevision: 1,
      message: null,
      actions: [],
    },
    {
      appId: "codex",
      installed: true,
      version: "1.2.0",
      state: "configured",
      modelId: "gpt-5",
      connectionId: "c1",
      appliedRevision: 1,
      message: null,
      actions: [],
    },
    {
      appId: "claude-desktop",
      installed: true,
      version: "0.9.0",
      state: "configured",
      modelId: "claude-sonnet-4-5",
      connectionId: "c1",
      appliedRevision: 1,
      message: null,
      actions: [],
    },
    {
      appId: "hermes",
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
};

const renderWorkspace = () =>
  render(
    <ThemeProvider defaultTheme="light" storageKey="test-cc-switch-theme">
      <BusinessWorkspace />
    </ThemeProvider>,
  );

beforeEach(() => {
  vi.clearAllMocks();
  localStorage.clear();
  api.status.mockResolvedValue(baseStatus);
  api.models.mockResolvedValue({
    models: ["claude-sonnet-4-5", "deepseek-v3", "gpt-5"],
    message: null,
  });
  api.diagnostics.mockResolvedValue('{"platform":"windows","ok":true}');
});

describe("Windows-first & cross-platform UX optimizations", () => {
  it("restores visible thin scrollbars in index.css and sets a non-empty window title in tauri.conf.json", () => {
    const css = readFileSync(
      path.resolve(process.cwd(), "src/index.css"),
      "utf8",
    );
    expect(css).not.toMatch(/::-webkit-scrollbar\s*\{\s*display:\s*none/i);
    expect(css).toContain("scrollbar-width: thin");

    const tauriConf = JSON.parse(
      readFileSync(
        path.resolve(process.cwd(), "src-tauri/tauri.conf.json"),
        "utf8",
      ),
    );
    expect(tauriConf.app.windows[0].title).toBe("CC Switch");
    expect(tauriConf.app.windows[0].hiddenTitle).toBe(true);
  });

  it("lets users browse and switch to any discovered model via searchable dropdown even when input already has a value", async () => {
    const user = userEvent.setup();
    renderWorkspace();
    const codexRow = within(
      await screen.findByRole("article", { name: "Codex客户端" }),
    );
    const input = codexRow.getByLabelText("Codex模型");
    await waitFor(() => expect(input).toHaveValue("gpt-5"));
    // Native browser datalist filtering trap must not be attached to input
    expect(input).not.toHaveAttribute("list");

    await user.click(codexRow.getByRole("button", { name: "选择Codex模型" }));
    // All discovered models must be visible despite current value "gpt-5"
    expect(
      await screen.findByRole("option", { name: /deepseek-v3/ }),
    ).toBeVisible();
    expect(
      screen.getByRole("option", { name: /claude-sonnet-4-5/ }),
    ).toBeVisible();
    await user.click(screen.getByRole("option", { name: /deepseek-v3/ }));
    expect(input).toHaveValue("deepseek-v3");
  });

  it("keeps the picker open when Enter confirms an IME candidate", async () => {
    const user = userEvent.setup();
    renderWorkspace();
    const row = within(
      await screen.findByRole("article", { name: "Codex客户端" }),
    );
    const model = row.getByLabelText("Codex模型");
    await waitFor(() => expect(model).toHaveValue("gpt-5"));
    await user.click(row.getByRole("button", { name: "选择Codex模型" }));
    const search = screen.getByRole("textbox", { name: "筛选模型列表" });

    fireEvent.change(search, { target: { value: "deep" } });
    fireEvent.keyDown(search, { key: "Enter", isComposing: true });
    expect(model).toHaveValue("gpt-5");
    expect(search).toBeVisible();
    // WebKit may report composition ended while still handling the IME key.
    fireEvent.keyDown(search, { key: "Enter", keyCode: 229 });
    expect(model).toHaveValue("gpt-5");
    await user.keyboard("{Enter}");
    expect(model).toHaveValue("deepseek-v3");
  });

  it("warns when model fallback is checked without any backup models and supports reordering backups", async () => {
    const user = userEvent.setup();
    renderWorkspace();
    const codexRow = within(
      await screen.findByRole("article", { name: "Codex客户端" }),
    );
    await screen.findByText("企业网关");
    await user.click(codexRow.getByRole("checkbox", { name: "启用模型降级" }));
    expect(codexRow.getByText(/尚未添加备用模型/)).toBeInTheDocument();

    await user.click(codexRow.getByRole("button", { name: "添加备用模型" }));
    await user.click(codexRow.getByRole("button", { name: "添加备用模型" }));
    const backups = codexRow.getAllByLabelText("Codex备用模型");
    await user.type(backups[0], "backup-first");
    await user.type(backups[1], "backup-second");

    await user.click(codexRow.getByRole("button", { name: "上移备用模型 2" }));
    const reordered = codexRow.getAllByLabelText("Codex备用模型");
    expect(reordered[0]).toHaveValue("backup-second");
    expect(reordered[1]).toHaveValue("backup-first");
  });

  it("supports toggling API key visibility and submitting connection form with Enter", async () => {
    const user = userEvent.setup();
    api.save.mockResolvedValue({ ...baseStatus.connections[0], revision: 2 });
    renderWorkspace();
    await screen.findByText("企业网关");
    await user.click(screen.getByRole("button", { name: "编辑连接" }));

    const keyInput = screen.getByLabelText("访问密钥");
    expect(keyInput).toHaveAttribute("type", "password");
    await user.click(screen.getByRole("button", { name: "显示访问密钥" }));
    expect(keyInput).toHaveAttribute("type", "text");
    await user.click(screen.getByRole("button", { name: "隐藏访问密钥" }));
    expect(keyInput).toHaveAttribute("type", "password");

    await user.type(keyInput, "  sk-trimmed-key  {Enter}");
    await waitFor(() =>
      expect(api.save).toHaveBeenCalledWith(
        expect.objectContaining({ apiKey: "sk-trimmed-key" }),
        1,
      ),
    );
  });

  it("aggregates multi-client batch launch messages without overwriting manual-exit warnings and skips cancelled CLI folder picker", async () => {
    const user = userEvent.setup();
    vi.mocked(open).mockResolvedValueOnce(null); // Cancel Claude Code directory picker
    api.launch
      .mockResolvedValueOnce({
        appId: "codex",
        launched: false,
        message: "请先在客户端保存任务并完全退出",
      })
      .mockResolvedValueOnce({
        appId: "claude-desktop",
        launched: true,
        message: "桌面端已启动",
      });

    renderWorkspace();
    const openBtn = await screen.findByRole("button", { name: "打开客户端" });
    await user.click(openBtn);

    await waitFor(() => expect(api.launch).toHaveBeenCalledTimes(2));
    const statusBanner = screen.getByRole("status");
    expect(statusBanner).toHaveTextContent("Claude Code");
    expect(statusBanner).toHaveTextContent("请先在客户端保存任务并完全退出");
    expect(statusBanner).toHaveTextContent("桌面端已启动");
  });

  it("keeps completed batch outcomes when a later client fails to launch", async () => {
    const user = userEvent.setup();
    vi.mocked(open).mockResolvedValueOnce("/example/project");
    api.launch
      .mockResolvedValueOnce({
        appId: "claude",
        launched: true,
        message: "会话已打开",
      })
      .mockResolvedValueOnce({
        appId: "codex",
        launched: false,
        message: "请先保存并退出",
      })
      .mockRejectedValueOnce(new Error("启动失败"));

    renderWorkspace();
    await user.click(await screen.findByRole("button", { name: "打开客户端" }));
    expect(await screen.findByRole("alert")).toHaveTextContent("启动失败");
    expect(screen.getByRole("status")).toHaveTextContent("会话已打开");
    expect(screen.getByRole("status")).toHaveTextContent("请先保存并退出");
  });

  it("persists Claude Code project directory and offers a one-click reopen shortcut", async () => {
    const user = userEvent.setup();
    localStorage.setItem("cc-switch-workspace-cli-dir", "D:\\Work\\my-app");
    api.launch.mockResolvedValue({
      appId: "claude",
      launched: true,
      message: "started",
    });

    renderWorkspace();
    const claudeRow = within(
      await screen.findByRole("article", { name: "Claude Code客户端" }),
    );
    const quickOpen = await claudeRow.findByRole("button", {
      name: /使用上次目录打开/,
    });
    await user.click(quickOpen);
    expect(open).not.toHaveBeenCalled();
    expect(api.launch).toHaveBeenCalledWith(
      "claude",
      "D:\\Work\\my-app",
      false,
    );
  });

  it("provides one-click copy in diagnostics dialog and lightweight preferences dialog for theme & tray behavior", async () => {
    const user = userEvent.setup();
    renderWorkspace();
    await screen.findByText("企业网关");

    // Diagnostics copy
    await user.click(screen.getByRole("button", { name: "诊断" }));
    const dialog = screen.getByRole("dialog", { name: "工作台诊断信息" });
    expect(dialog).toHaveFocus();
    await user.click(
      within(dialog).getByRole("button", { name: "复制诊断信息" }),
    );
    expect(copyText).toHaveBeenCalledWith('{"platform":"windows","ok":true}');
    expect(await within(dialog).findByText("已复制")).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "关闭诊断" }));

    // Lightweight preferences dialog (theme + Windows close-to-tray toggle)
    await user.click(screen.getByRole("button", { name: "界面与系统偏好" }));
    const prefsDialog = await screen.findByRole("dialog", {
      name: "界面与系统偏好",
    });
    await user.click(within(prefsDialog).getByRole("button", { name: "深色" }));
    expect(document.documentElement.classList.contains("dark")).toBe(true);
  });

  it("supports one-click apply-and-open on non-Codex desktop cards and syncs deeplink imports into workspace", async () => {
    const user = userEvent.setup();
    api.activate.mockImplementation(
      async (operationId, connectionId, revision, selections) => {
        api.status.mockResolvedValue({
          ...baseStatus,
          clients: baseStatus.clients.map((c) =>
            c.appId === "claude-desktop"
              ? {
                  ...c,
                  modelId: selections[0].modelId,
                  state: "configured",
                }
              : c,
          ),
        });
        return {
          operationId,
          connectionId,
          revision,
          state: "completed",
          items: [
            {
              appId: "claude-desktop",
              state: "succeeded",
              code: "APPLIED",
              message: "ok",
            },
          ],
        };
      },
    );
    api.launch.mockResolvedValue({
      appId: "claude-desktop",
      launched: true,
      message: "launched",
    });

    renderWorkspace();
    const desktopRow = within(
      await screen.findByRole("article", { name: "Claude Desktop客户端" }),
    );
    const input = desktopRow.getByLabelText("Claude Desktop模型");
    await user.clear(input);
    await user.type(input, "deepseek-v3");

    await user.click(
      desktopRow.getByRole("button", {
        name: "应用当前模型并启动 Claude Desktop",
      }),
    );
    expect(api.activate).toHaveBeenCalledWith(expect.any(String), "c1", 1, [
      { appId: "claude-desktop", modelId: "deepseek-v3" },
    ]);
    await waitFor(() =>
      expect(api.launch).toHaveBeenCalledWith("claude-desktop", null, false),
    );

    // Simulate ccswitch:// deeplink import bridge
    const importedStatus: WorkspaceStatus = {
      ...baseStatus,
      connections: [
        ...baseStatus.connections,
        {
          id: "c-imported",
          name: "深链接导入网关",
          baseUrl: "https://imported.example/v1",
          revision: 1,
          credentialConfigured: true,
          protocol: "messages",
        },
      ],
    };
    api.status.mockResolvedValue(importedStatus);
    await act(async () => {
      window.dispatchEvent(
        new CustomEvent("ccswitch:workspace-deeplink-imported", {
          detail: {
            connectionId: "c-imported",
            app: "claude",
            model: "imported-model-v1",
          },
        }),
      );
    });
    expect(await screen.findByText("深链接导入网关")).toBeInTheDocument();
    expect(screen.getByLabelText("Claude Code模型")).toHaveValue(
      "imported-model-v1",
    );
  });
});
