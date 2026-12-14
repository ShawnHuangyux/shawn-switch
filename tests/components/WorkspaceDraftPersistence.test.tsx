import { beforeEach, afterEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import { workspaceApi, type WorkspaceStatus } from "@/lib/api/workspace";
vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    status: vi.fn(),
    models: vi.fn(),
    activate: vi.fn(),
    launch: vi.fn(),
  },
}));
vi.mock("@tauri-apps/plugin-dialog", () => ({ open: vi.fn() }));
const api = vi.mocked(workspaceApi);
const key = "cc-switch-workspace-drafts-v1";
const initial: WorkspaceStatus = {
  operationEpoch: 0,
  connections: ["a", "b"].map((id) => ({
    id,
    name: `Connection ${id}`,
    baseUrl: `https://${id}.invalid`,
    revision: 1,
    credentialConfigured: true,
    protocol: "messages",
  })),
  clients: [
    {
      appId: "codex",
      installed: true,
      state: "configured",
      modelId: "original",
      connectionId: "a",
      appliedRevision: 1,
      version: null,
      message: null,
      actions: [],
    },
  ],
  runs: [],
};
beforeEach(() => {
  vi.resetAllMocks();
  localStorage.removeItem(key);
  api.status.mockResolvedValue(initial);
  api.models.mockResolvedValue({ models: ["original"], message: null });
});
afterEach(() => vi.restoreAllMocks());
async function start() {
  const view = render(<BusinessWorkspace />);
  await screen.findByText("Connection a");
  return view;
}
async function select(id: string) {
  await userEvent.click(
    screen.getByRole("button", { name: `Connection ${id}` }),
  );
}
async function typeModel(value: string) {
  await userEvent.clear(screen.getByLabelText("Codex模型"));
  if (value) await userEvent.type(screen.getByLabelText("Codex模型"), value);
}

describe("per-connection local drafts", () => {
  it("restores independent models, backup chains and selection across switching and reopening", async () => {
    const view = await start();
    await typeModel("draft-a");
    const codex = screen.getAllByRole("checkbox", { name: "启用模型降级" })[1];
    await userEvent.click(codex);
    await userEvent.click(screen.getByRole("button", { name: "添加备用模型" }));
    await userEvent.type(screen.getByLabelText("Codex备用模型"), "backup-a");
    await userEvent.click(screen.getByText("其他连接（1）"));
    await select("b");
    expect(screen.getByLabelText("Codex模型")).toHaveValue("");
    expect(screen.queryByLabelText("Codex备用模型")).not.toBeInTheDocument();
    await typeModel("draft-b");
    await userEvent.click(screen.getByRole("checkbox", { name: "Codex" }));
    await select("a");
    expect(screen.getByLabelText("Codex模型")).toHaveValue("draft-a");
    expect(screen.getByLabelText("Codex备用模型")).toHaveValue("backup-a");
    expect(screen.getByRole("checkbox", { name: "Codex" })).toBeChecked();
    await select("b");
    view.unmount();
    render(<BusinessWorkspace />);
    await screen.findByText("已选连接：Connection b · 修订 1");
    expect(screen.getByLabelText("Codex模型")).toHaveValue("draft-b");
    expect(screen.getByRole("checkbox", { name: "Codex" })).not.toBeChecked();
    expect(api.activate).not.toHaveBeenCalled();
    expect(api.launch).not.toHaveBeenCalled();
    expect(localStorage.getItem(key)).not.toMatch(/apiKey|baseUrl|credential/);
  });
  it("keeps intentional empty input across remount", async () => {
    const view = await start();
    await typeModel("");
    view.unmount();
    await start();
    expect(screen.getByLabelText("Codex模型")).toHaveValue("");
  });
  it("keeps in-memory drafts when storage writes fail", async () => {
    vi.spyOn(localStorage, "setItem").mockImplementation(() => {
      throw new Error("quota");
    });
    await start();
    await typeModel("offline-draft");
    await userEvent.click(screen.getByText("其他连接（1）"));
    await select("b");
    await select("a");
    expect(screen.getByLabelText("Codex模型")).toHaveValue("offline-draft");
    expect(screen.getByText(/无法保存本机草稿/)).toBeInTheDocument();
  });
  it.each([
    "{broken",
    JSON.stringify({ version: 100, selectedId: "b" }),
    JSON.stringify({
      version: 1,
      selectedId: "deleted",
      drafts: { a: { models: null } },
    }),
  ])("ignores invalid storage safely: %s", async (value) => {
    localStorage.setItem(key, value);
    await start();
    expect(screen.getByLabelText("Codex模型")).toHaveValue("original");
  });
  it("does not erase stored drafts while initial status is unavailable", async () => {
    const view = await start();
    await typeModel("keep-me");
    view.unmount();
    const before = localStorage.getItem(key);
    api.status.mockRejectedValueOnce(new Error("offline"));
    render(<BusinessWorkspace />);
    await screen.findByRole("alert");
    expect(localStorage.getItem(key)).toBe(before);
    await userEvent.click(screen.getByRole("button", { name: "重新读取状态" }));
    await waitFor(() =>
      expect(screen.getByLabelText("Codex模型")).toHaveValue("keep-me"),
    );
  });
});

const importedConnection = {
  ...initial.connections[0],
  id: "imported",
  name: "Imported",
};
const dispatchImport = () =>
  act(async () => {
    window.dispatchEvent(
      new CustomEvent("ccswitch:workspace-deeplink-imported", {
        detail: {
          connectionId: importedConnection.id,
          app: "codex",
          model: "imported-model",
        },
      }),
    );
  });

it("keeps an unsaved connection editor and restores the imported model on later selection", async () => {
  await start();
  await userEvent.click(screen.getByRole("button", { name: "编辑连接" }));
  await userEvent.clear(screen.getByLabelText("连接名称"));
  await userEvent.type(screen.getByLabelText("连接名称"), "unfinished changes");
  api.status.mockResolvedValue({
    ...initial,
    connections: [...initial.connections, importedConnection],
  });
  await dispatchImport();
  expect(screen.getByLabelText("连接名称")).toHaveValue("unfinished changes");
  await userEvent.click(screen.getByRole("button", { name: "取消" }));
  expect(
    screen.getByText("已选连接：Connection a · 修订 1"),
  ).toBeInTheDocument();
  await userEvent.click(screen.getByText("其他连接（2）"));
  await userEvent.click(screen.getByRole("button", { name: "Imported" }));
  expect(screen.getByLabelText("Codex模型")).toHaveValue("imported-model");
});

it("keeps a pending client launch on its original connection during import", async () => {
  let finish!: () => void;
  api.launch.mockImplementationOnce(async () => {
    await new Promise<void>((resolve) => {
      finish = resolve;
    });
    return { appId: "codex", launched: true, message: "launched" };
  });
  await start();
  await userEvent.click(screen.getByRole("button", { name: "打开客户端" }));
  await waitFor(() => expect(api.launch).toHaveBeenCalledOnce());
  api.status.mockResolvedValue({
    ...initial,
    connections: [...initial.connections, importedConnection],
  });
  await dispatchImport();
  expect(
    screen.getByText("已选连接：Connection a · 修订 1"),
  ).toBeInTheDocument();
  await act(async () => finish());
  await userEvent.click(screen.getByText("其他连接（2）"));
  await userEvent.click(screen.getByRole("button", { name: "Imported" }));
  expect(screen.getByLabelText("Codex模型")).toHaveValue("imported-model");
});

it("selects the first imported model from a pristine empty workspace", async () => {
  api.status.mockResolvedValue({ ...initial, connections: [] });
  render(<BusinessWorkspace />);
  await screen.findByLabelText("连接名称");
  api.status.mockResolvedValue({
    ...initial,
    connections: [importedConnection],
  });
  await dispatchImport();
  expect(screen.queryByLabelText("连接名称")).not.toBeInTheDocument();
  expect(screen.getByLabelText("Codex模型")).toHaveValue("imported-model");
});
