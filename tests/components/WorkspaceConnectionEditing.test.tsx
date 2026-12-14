import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import { workspaceApi, type WorkspaceStatus } from "@/lib/api/workspace";
import { listen } from "@tauri-apps/api/event";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn() }));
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
const initial: WorkspaceStatus = {
  operationEpoch: 0,
  connections: [
    {
      id: "a",
      name: "Connection A",
      baseUrl: "https://a.invalid/v1",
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
      modelFallbackPolicy: {
        enabled: true,
        chains: [{ primaryModel: "saved-model", fallbackModels: ["backup"] }],
      },
    },
  ],
  runs: [],
};
beforeEach(() => {
  vi.resetAllMocks();
  api.status.mockResolvedValue(initial);
  api.models.mockResolvedValue({
    models: ["saved-model", "backup"],
    message: null,
  });
  api.save.mockResolvedValue({ ...initial.connections[0], revision: 2 });
  api.validate.mockResolvedValue([
    {
      appId: "claude",
      modelId: "saved-model",
      revision: 1,
      valid: true,
      code: "VALID",
      message: "verified-before-edit",
      checkedAt: "now",
    },
  ]);
  api.activate.mockResolvedValue({
    operationId: "op",
    connectionId: "a",
    revision: 2,
    state: "completed",
    items: [],
  });
});

describe("connection editor preserves client choices", () => {
  it("shows the latest revision after two rapid tray switches", async () => {
    vi.mocked(listen).mockResolvedValue(() => {});
    render(<BusinessWorkspace />);
    await screen.findByText(/可选模型：2/);
    const subscription = vi
      .mocked(listen)
      .mock.calls.find(([name]) => name === "provider-switched");
    if (!subscription) throw new Error("Missing provider-switched listener");
    const [name, switched] = subscription;
    for (const revision of [2, 3]) {
      api.status.mockResolvedValueOnce({
        ...initial,
        connections: [{ ...initial.connections[0], revision }],
      });
      await act(async () => switched({ event: name, id: 1, payload: {} }));
    }
    expect(api.models).toHaveBeenLastCalledWith("a", 3);
  });

  it("keeps the saved revision when an earlier background refresh finishes late", async () => {
    const user = userEvent.setup();
    render(<BusinessWorkspace />);
    await screen.findByText(/可选模型：2/);
    let finishRefresh!: (value: WorkspaceStatus) => void;
    api.status.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          finishRefresh = resolve;
        }),
    );
    const visibility = vi.spyOn(document, "visibilityState", "get");
    try {
      for (const state of ["hidden", "visible"] as const) {
        visibility.mockReturnValue(state);
        act(() => {
          document.dispatchEvent(new Event("visibilitychange"));
        });
      }
    } finally {
      visibility.mockRestore();
    }
    expect(finishRefresh).toBeTypeOf("function");
    await user.click(screen.getByRole("button", { name: "编辑连接" }));
    await user.click(screen.getByRole("button", { name: "保存连接" }));
    await waitFor(() => expect(api.models).toHaveBeenLastCalledWith("a", 2));
    await act(async () => finishRefresh(initial));
    expect(api.models).toHaveBeenLastCalledWith("a", 2);
  });

  it("refreshes the catalog for a saved revision without discarding the chosen model", async () => {
    const user = userEvent.setup();
    render(<BusinessWorkspace />);
    await screen.findByText(/可选模型：2/);
    let resolveCatalog!: (value: { models: string[]; message: null }) => void;
    api.models.mockImplementationOnce(
      () =>
        new Promise((resolve) => {
          resolveCatalog = resolve;
        }),
    );
    await user.click(screen.getByRole("button", { name: "编辑连接" }));
    await user.clear(screen.getByLabelText("服务地址"));
    await user.type(
      screen.getByLabelText("服务地址"),
      "https://changed.invalid/v1",
    );
    await user.click(screen.getByRole("button", { name: "保存连接" }));
    await waitFor(() => expect(api.models).toHaveBeenLastCalledWith("a", 2));
    expect(screen.getByLabelText("Claude Code模型")).toHaveValue("saved-model");
    expect(document.querySelectorAll("datalist option")).toHaveLength(0);
    await act(async () =>
      resolveCatalog({ models: ["new-catalog-model"], message: null }),
    );
    expect(
      Array.from(document.querySelectorAll("datalist option")).map((option) =>
        option.getAttribute("value"),
      ),
    ).toEqual(Array(4).fill("new-catalog-model"));
    expect(screen.getByLabelText("Claude Code模型")).toHaveValue("saved-model");
  });

  it("preserves each client's independent draft and selection across repeated cancel", async () => {
    const user = userEvent.setup();
    api.status.mockResolvedValue({
      ...initial,
      clients: (["claude", "codex", "claude-desktop"] as const).map(
        (appId) => ({ ...initial.clients[0], appId }),
      ),
    });
    render(<BusinessWorkspace />);
    await screen.findByText(/可选模型：2/);
    const names = ["Claude Code", "Codex", "Claude Desktop"];
    for (const name of names) {
      await user.clear(screen.getByLabelText(`${name}模型`));
      await user.type(screen.getByLabelText(`${name}模型`), `${name}-draft`);
    }
    await user.click(screen.getByRole("checkbox", { name: "Codex" }));
    for (const entry of ["编辑连接", "新建连接", "编辑连接"]) {
      await user.click(screen.getByRole("button", { name: entry }));
      await user.click(screen.getByRole("button", { name: "取消" }));
      for (const name of names)
        expect(screen.getByLabelText(`${name}模型`)).toHaveValue(
          `${name}-draft`,
        );
      expect(screen.getByRole("checkbox", { name: "Codex" })).not.toBeChecked();
    }
  });

  it.each(["cancel edit", "cancel new", "save", "failed save"])(
    "retains models, backups and discovery after %s and applies the retained selection",
    async (action) => {
      const user = userEvent.setup();
      render(<BusinessWorkspace />);
      await screen.findByText(/可选模型：2/);
      await user.click(screen.getByRole("button", { name: "仅验证" }));
      await screen.findByText(/verified-before-edit/);
      await user.click(
        screen.getByRole("button", {
          name: action === "cancel new" ? "新建连接" : "编辑连接",
        }),
      );
      expect(screen.getByRole("button", { name: "检查并应用" })).toBeDisabled();
      expect(
        screen.queryByText(/verified-before-edit/),
      ).not.toBeInTheDocument();
      if (action === "failed save") {
        api.save.mockRejectedValueOnce(new Error("save rejected"));
        await user.click(screen.getByRole("button", { name: "保存连接" }));
        await screen.findByText("save rejected");
      }
      await user.click(
        screen.getByRole("button", {
          name: action === "save" ? "保存连接" : "取消",
        }),
      );
      await waitFor(() =>
        expect(screen.queryByLabelText("服务地址")).not.toBeInTheDocument(),
      );
      expect(screen.getByLabelText("Claude Code模型")).toHaveValue(
        "saved-model",
      );
      expect(screen.getByLabelText("Claude Code备用模型")).toHaveValue(
        "backup",
      );
      expect(screen.getByText(/可选模型：2/)).toBeInTheDocument();
      await user.click(screen.getByRole("button", { name: "检查并应用" }));
      await waitFor(() =>
        expect(api.activate).toHaveBeenCalledWith(
          expect.any(String),
          "a",
          action === "save" ? 2 : 1,
          [
            {
              appId: "claude",
              modelId: "saved-model",
              modelFallbackPolicy: initial.clients[0].modelFallbackPolicy,
            },
          ],
        ),
      );
    },
  );

  it.each(["unsaved-model", ""])(
    "preserves an unapplied draft including intentional empty input: %s",
    async (draft) => {
      const user = userEvent.setup();
      render(<BusinessWorkspace />);
      await screen.findByText(/可选模型：2/);
      await user.clear(screen.getByLabelText("Claude Code模型"));
      if (draft)
        await user.type(screen.getByLabelText("Claude Code模型"), draft);
      await user.click(screen.getByRole("button", { name: "编辑连接" }));
      await user.click(screen.getByRole("button", { name: "取消" }));
      expect(screen.getByLabelText("Claude Code模型")).toHaveValue(draft);
    },
  );

  it("does not copy the previous connection's models or backups into a saved new connection", async () => {
    const user = userEvent.setup();
    api.save.mockResolvedValue({
      ...initial.connections[0],
      id: "b",
      name: "Connection B",
    });
    render(<BusinessWorkspace />);
    await screen.findByText(/可选模型：2/);
    await user.click(screen.getByRole("button", { name: "新建连接" }));
    await user.type(screen.getByLabelText("服务地址"), "https://b.invalid/v1");
    await user.click(screen.getByRole("button", { name: "保存连接" }));
    await screen.findByText("Connection B");
    expect(screen.getByLabelText("Claude Code模型")).toHaveValue("");
    expect(
      screen.queryByLabelText("Claude Code备用模型"),
    ).not.toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(api.activate).not.toHaveBeenCalled();
  });
});

it("locks the submitted connection until save resolves, preserving edits on failure", async () => {
  const user = userEvent.setup();
  let rejectSave!: (error: Error) => void;
  api.save.mockReturnValueOnce(
    new Promise((_, reject) => {
      rejectSave = reject;
    }),
  );
  render(<BusinessWorkspace />);
  await user.click(await screen.findByRole("button", { name: "编辑连接" }));
  const fields = ["连接名称", "服务地址", "访问密钥", "协议"].map((name) =>
    screen.getByLabelText(name),
  );
  await user.type(fields[0], " updated");
  await user.type(fields[2], "fixture-value");
  await user.click(screen.getByRole("button", { name: "保存连接" }));
  for (const field of fields) expect(field).toBeDisabled();
  await user.keyboard("{Escape}");
  expect(screen.getByRole("button", { name: "取消" })).toBeDisabled();
  await act(async () => rejectSave(new Error("SAVE_FAILED")));
  expect(await screen.findByRole("alert")).toHaveTextContent("SAVE_FAILED");
  for (const field of fields) expect(field).toBeEnabled();
  expect(fields[0]).toHaveValue("Connection A updated");
  expect(fields[2]).toHaveValue("fixture-value");
  await user.clear(fields[0]);
  await user.type(fields[0], "corrected");
  await user.click(screen.getByRole("button", { name: "保存连接" }));
  expect(api.save).toHaveBeenCalledTimes(2);
  expect(api.save.mock.calls[1][0].name).toBe("corrected");
});
