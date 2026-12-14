import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import {
  workspaceApi,
  type WorkspaceAppId,
  type WorkspaceStatus,
} from "@/lib/api/workspace";

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    status: vi.fn(),
    models: vi.fn(),
    launch: vi.fn(),
    activate: vi.fn(),
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn(), ask: vi.fn() }));
const api = vi.mocked(workspaceApi);

beforeEach(() => {
  vi.resetAllMocks();
  vi.mocked(open).mockResolvedValue("/tmp/project");
  vi.mocked(ask).mockResolvedValue(false);
  api.models.mockResolvedValue({ models: ["original"], message: null });
  api.launch.mockImplementation(async (appId) => ({
    appId,
    launched: true,
    message: "submitted",
  }));
});

async function renderWorkspace(...ids: WorkspaceAppId[]) {
  const status: WorkspaceStatus = {
    operationEpoch: 0,
    connections: [
      {
        id: "a",
        name: "公司网关",
        baseUrl: "https://gateway.invalid",
        revision: 1,
        credentialConfigured: true,
        protocol: "messages",
      },
    ],
    clients: ids.map((appId) => ({
      appId,
      installed: true,
      version: null,
      state: "restart_required",
      modelId: "original",
      connectionId: "a",
      appliedRevision: 1,
      message: null,
      actions: [],
    })),
    runs: [],
  };
  api.status.mockResolvedValue(status);
  render(<BusinessWorkspace />);
  await screen.findByRole("button", { name: "打开客户端" });
  return userEvent.setup();
}

describe("workspace restart confirmation", () => {
  it.each([
    ["codex", "打开客户端", "Codex"],
    ["claude-desktop", "重启 Claude Desktop", "Claude Desktop"],
    ["codex", "重启 Codex", "Codex"],
  ] as const)("honors a declined %s restart via %s", async (id, name, app) => {
    const user = await renderWorkspace(id);
    await user.click(screen.getByRole("button", { name }));
    expect(ask).toHaveBeenCalledTimes(1);
    expect(vi.mocked(ask).mock.calls[0][0]).toContain(app);
    expect(api.launch).not.toHaveBeenCalled();
    expect(api.activate).not.toHaveBeenCalled();
    expect(screen.getByRole("button", { name })).toBeEnabled();
  });

  it("does not open any selected app or CLI picker if the restart batch is declined with a pending draft", async () => {
    const user = await renderWorkspace("claude", "codex", "claude-desktop");
    await user.type(screen.getByLabelText("Codex模型"), "-draft");
    await user.click(
      screen.getByRole("button", { name: "打开所选已配置应用" }),
    );
    expect(ask).toHaveBeenCalledTimes(1);
    const [message] = vi.mocked(ask).mock.calls[0];
    expect(message).toContain("Codex");
    expect(message).toContain("Claude Desktop");
    expect(message).not.toContain("Claude Code");
    expect(open).not.toHaveBeenCalled();
    expect(api.launch).not.toHaveBeenCalled();
    expect(api.activate).not.toHaveBeenCalled();
    expect(screen.getByLabelText("Codex模型")).toHaveValue("original-draft");
  });

  it("waits for one confirmation before starting both desktop clients", async () => {
    let accept!: (answer: boolean) => void;
    vi.mocked(ask).mockReturnValueOnce(
      new Promise((resolve) => {
        accept = resolve;
      }),
    );
    const user = await renderWorkspace("codex", "claude-desktop");
    const applyButton = screen.getByRole("button", { name: "检查并应用" });
    await user.click(screen.getByRole("button", { name: "打开客户端" }));
    expect(ask).toHaveBeenCalledTimes(1);
    expect(api.launch).not.toHaveBeenCalled();
    expect(applyButton).toBeDisabled();
    await act(async () => accept(true));
    await waitFor(() => expect(api.launch).toHaveBeenCalledTimes(2));
    expect(api.launch).toHaveBeenCalledWith("codex", null, true);
    expect(api.launch).toHaveBeenCalledWith("claude-desktop", null, true);
    expect(ask).toHaveBeenCalledTimes(1);
  });

  it("keeps the batch closed and unlocks the workspace if the system dialog fails", async () => {
    vi.mocked(ask).mockRejectedValueOnce(new Error("dialog unavailable"));
    const user = await renderWorkspace("codex", "claude-desktop");
    await user.click(screen.getByRole("button", { name: "打开客户端" }));
    expect(ask).toHaveBeenCalledTimes(1);
    expect(api.launch).not.toHaveBeenCalled();
    expect(await screen.findByRole("alert")).toHaveTextContent(
      "dialog unavailable",
    );
    expect(screen.getByRole("button", { name: "打开客户端" })).toBeEnabled();
  });

  it("skips desktop confirmation for new CLI sessions", async () => {
    const user = await renderWorkspace("claude", "hermes");
    await user.click(screen.getByRole("button", { name: "打开客户端" }));
    await waitFor(() => expect(api.launch).toHaveBeenCalledTimes(2));
    expect(ask).not.toHaveBeenCalled();
  });
});
