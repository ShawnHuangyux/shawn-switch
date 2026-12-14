import { beforeEach, describe, expect, it, vi } from "vitest";
import { render, screen, waitFor, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import { protocolFailureHint } from "@/components/workspace/ConnectionProtocolField";
import {
  workspaceApi,
  type ConnectionProtocol,
  type WorkspaceStatus,
} from "@/lib/api/workspace";

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    status: vi.fn(),
    models: vi.fn(),
    save: vi.fn(),
    validate: vi.fn(),
    activate: vi.fn(),
    run: vi.fn(),
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
const api = vi.mocked(workspaceApi);
const protocols: ConnectionProtocol[] = ["messages", "chat", "responses"];
const initial: WorkspaceStatus = {
  operationEpoch: 0,
  connections: [
    {
      id: "protocol-connection",
      name: "协议测试连接",
      baseUrl: "https://protocol.invalid/v1",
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
      connectionId: "protocol-connection",
      appliedRevision: 1,
      message: null,
      actions: [],
    },
  ],
  runs: [],
};
beforeEach(() => {
  vi.resetAllMocks();
  localStorage.clear();
  api.status.mockResolvedValue(initial);
  api.models.mockResolvedValue({ models: ["saved-model"], message: null });
  api.save.mockImplementation(async (draft) => ({
    ...initial.connections[0],
    ...draft,
    revision: 2,
  }));
});

async function renderAndEdit() {
  const user = userEvent.setup();
  render(<BusinessWorkspace />);
  await screen.findByText("协议测试连接");
  await user.clear(screen.getByLabelText("Claude Code模型"));
  await user.type(screen.getByLabelText("Claude Code模型"), "unsaved-draft");
  await user.click(screen.getByRole("button", { name: "编辑连接" }));
  return user;
}

describe("workspace protocol guidance", () => {
  it("removes stale Messages failure guidance after switching to a Responses connection", async () => {
    api.status.mockResolvedValue({
      ...initial,
      connections: [
        ...initial.connections,
        {
          ...initial.connections[0],
          id: "responses-connection",
          name: "Responses连接",
          protocol: "responses",
        },
      ],
    });
    api.validate.mockRejectedValue(new Error("original transport timeout"));
    render(<BusinessWorkspace />);
    await screen.findByText("协议测试连接");
    await userEvent.click(screen.getByRole("button", { name: "仅验证" }));
    expect(
      await screen.findByText(protocolFailureHint("messages")),
    ).toBeInTheDocument();
    await userEvent.click(screen.getByText("其他连接（1）"));
    await userEvent.click(
      screen.getByRole("button", { name: "Responses连接" }),
    );
    expect(
      screen.getByText("已选连接：Responses连接 · 修订 1"),
    ).toBeInTheDocument();
    expect(
      screen.queryByText(protocolFailureHint("messages")),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByText(protocolFailureHint("responses")),
    ).not.toBeInTheDocument();
  });

  it.each(protocols)(
    "saves the explicitly selected %s protocol and preserves the model draft",
    async (protocol) => {
      const user = await renderAndEdit();
      expect(screen.getByLabelText("协议")).toBeVisible();
      await user.selectOptions(screen.getByLabelText("协议"), protocol);
      await user.click(screen.getByRole("button", { name: "保存连接" }));
      await waitFor(() =>
        expect(api.save).toHaveBeenCalledWith(
          {
            id: "protocol-connection",
            name: "协议测试连接",
            baseUrl: "https://protocol.invalid/v1",
            apiKey: undefined,
            protocol,
          },
          1,
        ),
      );
      await waitFor(() =>
        expect(screen.queryByLabelText("服务地址")).not.toBeInTheDocument(),
      );
      expect(screen.getByLabelText("Claude Code模型")).toHaveValue(
        "unsaved-draft",
      );
      await user.click(screen.getByRole("button", { name: "编辑连接" }));
      expect(screen.getByLabelText("协议")).toHaveValue(protocol);
      expect(api.activate).not.toHaveBeenCalled();
    },
  );

  it("does not save a protocol change on cancel and reopens the saved protocol", async () => {
    const user = await renderAndEdit();
    await user.selectOptions(screen.getByLabelText("协议"), "responses");
    await user.click(screen.getByRole("button", { name: "取消" }));
    expect(api.save).not.toHaveBeenCalled();
    expect(screen.getByLabelText("Claude Code模型")).toHaveValue(
      "unsaved-draft",
    );
    await user.click(screen.getByRole("button", { name: "编辑连接" }));
    expect(screen.getByLabelText("协议")).toHaveValue("messages");
  });

  it.each(protocols)(
    "keeps a failed validation's original message and adds %s guidance",
    async (protocol) => {
      api.status.mockResolvedValue({
        ...initial,
        connections: [{ ...initial.connections[0], protocol }],
      });
      api.validate.mockResolvedValue([
        {
          appId: "claude",
          modelId: "saved-model",
          revision: 1,
          valid: false,
          code: "MODEL_DENIED",
          message: "original model access denied",
          checkedAt: "now",
        },
      ]);
      render(<BusinessWorkspace />);
      await screen.findByText("协议测试连接");
      await userEvent.click(screen.getByRole("button", { name: "仅验证" }));
      const row = within(
        screen.getByRole("article", { name: "Claude Code客户端" }),
      );
      expect(
        await row.findByText(/original model access denied/),
      ).toBeInTheDocument();
      expect(row.getByText(protocolFailureHint(protocol))).toBeInTheDocument();
      expect(screen.getByLabelText("Claude Code模型")).toHaveValue(
        "saved-model",
      );
      expect(api.save).not.toHaveBeenCalled();
    },
  );

  it.each(protocols)(
    "keeps a thrown validation error and adds %s guidance",
    async (protocol) => {
      api.status.mockResolvedValue({
        ...initial,
        connections: [{ ...initial.connections[0], protocol }],
      });
      api.validate.mockRejectedValue(new Error("original transport timeout"));
      render(<BusinessWorkspace />);
      await screen.findByText("协议测试连接");
      await userEvent.click(screen.getByRole("button", { name: "仅验证" }));
      expect(await screen.findByRole("alert")).toHaveTextContent(
        "original transport timeout",
      );
      expect(
        screen.getByText(protocolFailureHint(protocol)),
      ).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "仅验证" })).toBeEnabled();
      expect(screen.getByLabelText("Claude Code模型")).toHaveValue(
        "saved-model",
      );
      expect(api.save).not.toHaveBeenCalled();
    },
  );
});
