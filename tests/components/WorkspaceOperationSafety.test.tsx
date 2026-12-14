import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { BusinessWorkspace } from "@/components/workspace/BusinessWorkspace";
import {
  workspaceApi,
  type ActivationRun,
  type WorkspaceStatus,
} from "@/lib/api/workspace";

vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: {
    status: vi.fn(),
    models: vi.fn(),
    save: vi.fn(),
    activate: vi.fn(),
    cancel: vi.fn(),
    run: vi.fn(),
  },
}));

const api = vi.mocked(workspaceApi);
const status: WorkspaceStatus = {
  operationEpoch: 0,
  connections: ["a", "b"].map((id) => ({
    id,
    name: `Gateway ${id}`,
    baseUrl: `https://${id}.invalid/v1`,
    revision: 1,
    protocol: "messages",
    credentialConfigured: true,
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

const failedRun = (operationId: string): ActivationRun => ({
  operationId,
  connectionId: "a",
  revision: 1,
  state: "completed",
  items: [
    { appId: "codex", state: "failed", code: "TIMEOUT", message: "timeout" },
  ],
});

function pendingRun() {
  let finish!: (value: ActivationRun) => void;
  const promise = new Promise<ActivationRun>((resolve) => {
    finish = resolve;
  });
  return { promise, finish };
}

beforeEach(() => {
  vi.resetAllMocks();
  api.status.mockResolvedValue(status);
  api.models.mockResolvedValue({ models: ["model-a"], message: null });
  api.activate.mockImplementation(async (id) => failedRun(id));
  api.run.mockResolvedValue(null);
});

afterEach(() => localStorage.removeItem("cc-switch-workspace-run-selections"));

async function startApplication() {
  const user = userEvent.setup();
  const view = render(<BusinessWorkspace />);
  await screen.findByText("Gateway a");
  await user.click(screen.getByRole("button", { name: "检查并应用" }));
  return { user, view };
}

function expectRetryBlocked() {
  const retry = screen.queryByRole("button", { name: /仅重试失败项/ });
  if (retry) expect(retry).toBeDisabled();
}

describe("retry ownership", () => {
  it("requires switching back to the failed connection before retrying its original model", async () => {
    const { user } = await startApplication();
    await screen.findByRole("button", { name: /仅重试失败项/ });
    await user.click(screen.getByText(/其他连接（/));
    await user.click(screen.getByRole("button", { name: "Gateway b" }));
    await screen.findByText("https://b.invalid/v1");
    expectRetryBlocked();
    expect(api.activate).toHaveBeenCalledTimes(1);

    await user.click(screen.getByRole("button", { name: "Gateway a" }));
    await user.click(screen.getByRole("button", { name: /仅重试失败项/ }));
    expect(api.activate).toHaveBeenNthCalledWith(
      2,
      expect.any(String),
      "a",
      1,
      [{ appId: "codex", modelId: "model-a" }],
    );
  });

  it("blocks retries after editing the same connection to a new revision", async () => {
    api.save.mockResolvedValue({ ...status.connections[0], revision: 2 });
    const { user } = await startApplication();
    await screen.findByRole("button", { name: /仅重试失败项/ });
    await user.click(screen.getByRole("button", { name: "编辑连接" }));
    await user.click(screen.getByRole("button", { name: "保存连接" }));
    await screen.findByText("v2");
    expectRetryBlocked();
  });

  it("restores a matching snapshot but rejects one from a different operation", async () => {
    const { view } = await startApplication();
    await screen.findByRole("button", { name: /仅重试失败项/ });
    const id = api.activate.mock.calls[0][0];
    view.unmount();

    api.status.mockResolvedValue({ ...status, runs: [failedRun(id)] });
    const same = render(<BusinessWorkspace />);
    expect(
      await screen.findByRole("button", { name: /仅重试失败项/ }),
    ).toBeEnabled();
    same.unmount();

    api.status.mockResolvedValue({ ...status, runs: [failedRun("other")] });
    render(<BusinessWorkspace />);
    await screen.findByText(/最近一次操作/);
    expectRetryBlocked();
  });
});

describe("activation cancellation", () => {
  it("submits a single cancellation while its response is pending", async () => {
    api.activate.mockReturnValue(pendingRun().promise);
    api.cancel.mockReturnValue(pendingRun().promise);
    const { user } = await startApplication();
    const cancel = await screen.findByRole("button", { name: "取消操作" });
    await user.dblClick(cancel);
    expect(api.cancel).toHaveBeenCalledTimes(1);
  });

  it.each(["running", "completed"] as const)(
    "ignores a late %s cancellation reply after successful activation",
    async (state) => {
      const apply = pendingRun();
      const cancel = pendingRun();
      api.activate.mockReturnValue(apply.promise);
      api.cancel.mockReturnValue(cancel.promise);
      const { user } = await startApplication();
      await user.click(await screen.findByRole("button", { name: "取消操作" }));
      const completed: ActivationRun = {
        ...failedRun(api.activate.mock.calls[0][0]),
        items: [
          {
            appId: "codex",
            state: "succeeded",
            code: "OK",
            message: "applied",
          },
        ],
      };
      await act(async () => apply.finish(completed));
      await screen.findByText(/配置已应用；请按需手动打开客户端/);
      await act(async () => cancel.finish({ ...completed, state }));
      expect(screen.getByText(/最近一次操作/)).toHaveTextContent("已完成");
      expect(
        screen.queryByText(/配置已应用；请按需手动打开客户端/),
      ).toBeInTheDocument();
      expect(screen.getByRole("button", { name: "检查并应用" })).toBeEnabled();
    },
  );
});

it("keeps an acknowledged cancellation locked until the backend stops", async () => {
  const apply = pendingRun();
  api.activate.mockReturnValue(apply.promise);
  api.cancel.mockImplementation(async (id) => ({
    ...failedRun(id),
    state: "running",
    items: [],
  }));
  const { user } = await startApplication();
  await user.click(await screen.findByRole("button", { name: "取消操作" }));
  expect(await screen.findByText(/安全边界/)).toBeInTheDocument();
  expect(
    screen.getByRole("button", { name: /取消操作|取消中/ }),
  ).toBeDisabled();
  await act(async () =>
    apply.finish({
      ...failedRun(api.activate.mock.calls[0][0]),
      state: "cancelled",
      items: [],
    }),
  );
  expect(screen.getByText(/操作已取消/)).toHaveAttribute("role", "status");
});

it("releases a rejected cancellation for retry and reports an already completed run", async () => {
  api.activate.mockReturnValue(pendingRun().promise);
  api.cancel
    .mockRejectedValueOnce(new Error("CANCEL_FAILED"))
    .mockImplementation(async (id) => failedRun(id));
  const { user } = await startApplication();
  await user.click(await screen.findByRole("button", { name: "取消操作" }));
  expect(await screen.findByRole("alert")).toHaveTextContent("CANCEL_FAILED");
  await user.click(screen.getByRole("button", { name: "取消操作" }));
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(screen.getByText(/最近一次操作/)).toHaveTextContent("已完成");
  expect(screen.queryByText(/安全边界/)).not.toBeInTheDocument();
});

it.each(["lost", "stale"] as const)(
  "retains a terminal cancel response when activation recovery is %s",
  async (mode) => {
    let rejectApply!: (error: Error) => void;
    api.activate.mockReturnValue(
      new Promise((_, reject) => {
        rejectApply = reject;
      }),
    );
    const lookup = pendingRun();
    api.run.mockReturnValue(lookup.promise);
    api.cancel.mockImplementation(async (id) => ({
      ...failedRun(id),
      state: "cancelled",
      items: [],
    }));
    const { user } = await startApplication();
    const id = api.activate.mock.calls[0][0];
    const loseResponse = () =>
      act(async () => rejectApply(new Error("IPC lost")));
    if (mode === "stale") await loseResponse();
    await user.click(screen.getByRole("button", { name: "取消操作" }));
    if (mode === "lost") {
      api.run.mockRejectedValue(new Error("journal unavailable"));
      await loseResponse();
    } else {
      await act(async () =>
        lookup.finish({ ...failedRun(id), state: "running", items: [] }),
      );
    }
    expect(screen.getByText(/最近一次操作/)).toHaveTextContent("已取消");
    expect(screen.getByText(/操作已取消/)).toHaveAttribute("role", "status");
    expect(api.status).toHaveBeenCalledTimes(2);
    expect(screen.getByRole("button", { name: "检查并应用" })).toBeEnabled();
  },
);

it("refreshes client bindings after the recovered run stops, never while it is running", async () => {
  api.activate.mockRejectedValueOnce(new Error("IPC lost"));
  api.run.mockImplementation(async (id) => ({
    ...failedRun(id),
    state: "running",
    items: [],
  }));
  api.cancel.mockImplementation(async (id) => ({
    ...failedRun(id),
    state: "cancelled",
    items: [],
  }));
  const { user } = await startApplication();
  await screen.findByText(/已查询到后端操作记录/);
  expect(api.status).toHaveBeenCalledTimes(1);
  await user.click(screen.getByRole("button", { name: "取消操作" }));
  expect(screen.getByText(/操作已取消/)).toHaveAttribute("role", "status");
  expect(api.status).toHaveBeenCalledTimes(2);
  expect(screen.getByRole("button", { name: "检查并应用" })).toBeEnabled();
});
