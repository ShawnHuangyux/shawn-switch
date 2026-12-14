import { beforeEach, describe, expect, it, vi } from "vitest";
import { act, render, screen, within } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import {
  workspaceApi,
  type ActivationRun,
  type ValidationResult,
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
const connection = {
  id: "c",
  name: "Fixture",
  baseUrl: "https://example.invalid",
  revision: 1,
  credentialConfigured: true,
  protocol: "messages" as const,
};
const checked: ValidationResult[] = [
  {
    appId: "claude",
    modelId: "primary",
    revision: 1,
    valid: true,
    code: "VALID",
    message: "old policy confirmed",
    checkedAt: "now",
  },
];
const completed: ActivationRun = {
  operationId: "op",
  connectionId: "c",
  revision: 1,
  state: "completed",
  items: [],
};
const deferred = <T,>() => {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
};
beforeEach(() => {
  vi.resetAllMocks();
  api.status.mockResolvedValue({
    operationEpoch: 0,
    connections: [connection],
    runs: [],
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
    ],
  });
  api.models.mockResolvedValue({ models: [], message: null });
  api.validate.mockResolvedValue(checked);
  api.activate.mockResolvedValue(completed);
  api.save.mockResolvedValue({ ...connection, revision: 2 });
  api.run.mockResolvedValue(null);
});

const configure = async () => {
  const user = userEvent.setup();
  render(<BusinessWorkspace onAdvanced={vi.fn()} />);
  await screen.findByText("Fixture");
  const row = within(
    screen.getByRole("article", { name: "Claude Code客户端" }),
  );
  await user.type(row.getByLabelText("Claude Code模型"), "primary");
  await user.click(row.getByRole("checkbox", { name: "启用模型降级" }));
  await user.click(row.getByRole("button", { name: "添加备用模型" }));
  await user.type(row.getByLabelText("Claude Code备用模型"), "backup");
  return { user, row };
};

describe("workspace fallback reliability", () => {
  it.each([false, true])(
    "removes unfinished rows when leaving a primary while preserving its real backups (%s)",
    async (keepBackup) => {
      const { user, row } = await configure();
      if (!keepBackup)
        await user.clear(row.getByLabelText("Claude Code备用模型"));
      else await user.click(row.getByRole("button", { name: "添加备用模型" }));
      await user.clear(row.getByLabelText("Claude Code模型"));
      await user.type(row.getByLabelText("Claude Code模型"), "primary-b");
      await user.click(row.getByRole("button", { name: "添加备用模型" }));
      await user.type(row.getByLabelText("Claude Code备用模型"), "backup-b");
      await user.click(screen.getByRole("button", { name: "检查并应用" }));
      expect(
        api.activate.mock.calls[0][3][0].modelFallbackPolicy?.chains,
      ).toEqual([
        {
          primaryModel: "primary",
          fallbackModels: keepBackup ? ["backup"] : [],
        },
        { primaryModel: "primary-b", fallbackModels: ["backup-b"] },
      ]);
    },
  );

  it("renders valid persisted chains whose empty fallback list was omitted by serde", async () => {
    const user = userEvent.setup();
    const initial = await api.status();
    api.status.mockResolvedValue({
      ...initial,
      clients: initial.clients.map((client) => ({
        ...client,
        modelFallbackPolicy: {
          enabled: true,
          chains: [
            { primaryModel: "no-fallback" },
            { primaryModel: "primary", fallbackModels: ["backup"] },
          ],
        },
      })),
    });
    render(<BusinessWorkspace onAdvanced={vi.fn()} />);
    await user.type(await screen.findByLabelText("Claude Code模型"), "primary");
    const inputs = await screen.findAllByLabelText("Claude Code备用模型");
    expect(inputs).toHaveLength(1);
    expect(inputs[0]).toHaveValue("backup");
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(
      api.activate.mock.calls[0][3][0].modelFallbackPolicy?.chains,
    ).toEqual([
      { primaryModel: "no-fallback", fallbackModels: [] },
      { primaryModel: "primary", fallbackModels: ["backup"] },
    ]);
    await user.clear(inputs[0]);
    await user.type(inputs[0], "new-backup");
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(
      api.activate.mock.calls[1][3][0].modelFallbackPolicy?.chains,
    ).toEqual([
      { primaryModel: "no-fallback", fallbackModels: [] },
      { primaryModel: "primary", fallbackModels: ["new-backup"] },
    ]);
  });

  it.each(["separate", "shared"])(
    "edits only the selected primary chain with %s backups",
    async (kind) => {
      const user = userEvent.setup();
      const initial = await api.status();
      const backupB = kind === "shared" ? "backup-a" : "backup-b";
      api.status.mockResolvedValue({
        ...initial,
        clients: initial.clients.map((client) => ({
          ...client,
          connectionId: "c",
          modelId: "primary-a",
          modelFallbackPolicy: {
            enabled: true,
            chains: [
              { primaryModel: "primary-a", fallbackModels: ["backup-a"] },
              { primaryModel: "primary-b", fallbackModels: [backupB] },
            ],
          },
        })),
      });
      render(<BusinessWorkspace />);
      const inputs = await screen.findAllByLabelText("Claude Code备用模型");
      expect(inputs).toHaveLength(1);
      expect(inputs[0]).toHaveValue("backup-a");
      await user.clear(inputs[0]);
      await user.type(inputs[0], "new-a");
      await user.clear(screen.getByLabelText("Claude Code模型"));
      await user.type(screen.getByLabelText("Claude Code模型"), "primary-b");
      expect(screen.getByLabelText("Claude Code备用模型")).toHaveValue(backupB);
      await user.click(screen.getByRole("button", { name: "检查并应用" }));
      expect(
        api.activate.mock.calls[0][3][0].modelFallbackPolicy?.chains,
      ).toEqual([
        { primaryModel: "primary-a", fallbackModels: ["new-a"] },
        { primaryModel: "primary-b", fallbackModels: [backupB] },
      ]);
    },
  );

  it.each(["policy", "enabled"])(
    "invalidates validation after changing %s",
    async (change) => {
      const { user, row } = await configure();
      await user.click(screen.getByRole("button", { name: "仅验证" }));
      expect(
        await screen.findByText(/old policy confirmed/),
      ).toBeInTheDocument();
      if (change === "policy")
        await user.type(row.getByLabelText("Claude Code备用模型"), "2");
      else await user.click(row.getByRole("checkbox", { name: "Claude Code" }));
      expect(
        screen.queryByText(/old policy confirmed/),
      ).not.toBeInTheDocument();
      expect(
        screen.queryByText("验证通过，可应用配置。"),
      ).not.toBeInTheDocument();
    },
  );

  it.each(["仅验证", "检查并应用"])(
    "locks all chain controls while %s is pending",
    async (action) => {
      const pendingValidation = deferred<ValidationResult[]>();
      const pendingActivation = deferred<ActivationRun>();
      api.validate.mockReturnValue(pendingValidation.promise);
      api.activate.mockReturnValue(pendingActivation.promise);
      const { user, row } = await configure();
      await user.click(screen.getByRole("button", { name: action }));
      expect(row.getByLabelText("Claude Code模型")).toBeDisabled();
      expect(row.getByLabelText("Claude Code备用模型")).toBeDisabled();
      expect(row.getByRole("button", { name: "删除备用模型" })).toBeDisabled();
      expect(row.getByRole("button", { name: "添加备用模型" })).toBeDisabled();
      await act(async () => {
        pendingValidation.resolve(checked);
        pendingActivation.resolve(completed);
      });
    },
  );

  it("locks edits during validation and invalidates the result after a subsequent connection edit", async () => {
    const pending = deferred<ValidationResult[]>();
    api.validate.mockReturnValue(pending.promise);
    const { user } = await configure();
    await user.click(screen.getByRole("button", { name: "仅验证" }));
    expect(screen.getByRole("button", { name: "编辑连接" })).toBeDisabled();
    await act(async () => pending.resolve(checked));
    expect(await screen.findByText(/old policy confirmed/)).toBeInTheDocument();
    await user.click(screen.getByRole("button", { name: "编辑连接" }));
    await user.click(screen.getByRole("button", { name: "保存连接" }));
    expect(await screen.findByText("v2")).toBeInTheDocument();
    expect(screen.queryByText(/old policy confirmed/)).not.toBeInTheDocument();
    expect(
      screen.queryByText("验证通过，可应用配置。"),
    ).not.toBeInTheDocument();
  });

  it("sends independent policy state and preserves legacy clients without a policy", async () => {
    const { user, row } = await configure();
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(api.activate.mock.calls[0][3]).toEqual([
      {
        appId: "claude",
        modelId: "primary",
        modelFallbackPolicy: {
          enabled: true,
          chains: [{ primaryModel: "primary", fallbackModels: ["backup"] }],
        },
      },
    ]);
    await user.click(row.getByRole("checkbox", { name: "启用模型降级" }));
    await user.click(screen.getByRole("button", { name: "检查并应用" }));
    expect(api.activate.mock.calls[1][3]).toEqual([
      { appId: "claude", modelId: "primary" },
    ]);
  });
});
