import { act, fireEvent, render, screen } from "@testing-library/react";
import { beforeEach, afterEach, expect, it, vi } from "vitest";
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
    activate: vi.fn(),
    run: vi.fn(),
    launch: vi.fn(),
    cancel: vi.fn(),
  },
}));
const api = vi.mocked(workspaceApi);
const running: ActivationRun = {
  operationId: "first",
  connectionId: "a",
  revision: 1,
  state: "running",
  items: [],
};
const finished: ActivationRun = {
  ...running,
  state: "completed",
  items: [{ appId: "codex", state: "succeeded", code: "OK", message: "done" }],
};
const status: WorkspaceStatus = {
  operationEpoch: 0,
  connections: [
    {
      id: "a",
      name: "Gateway",
      baseUrl: "https://a.invalid/v1",
      revision: 1,
      protocol: "messages",
      credentialConfigured: true,
    },
  ],
  clients: [
    {
      appId: "codex",
      installed: true,
      version: null,
      state: "configured",
      modelId: "m",
      connectionId: "a",
      appliedRevision: 1,
      message: null,
      actions: [],
    },
  ],
  runs: [running],
};
const button = (name: string) => screen.getByRole("button", { name });
const tick = (ms: number) =>
  act(async () => {
    await vi.advanceTimersByTimeAsync(ms);
  });
const mount = async () => {
  await act(async () => {
    render(<BusinessWorkspace />);
  });
};
beforeEach(() => {
  vi.useFakeTimers();
  vi.resetAllMocks();
  api.status.mockResolvedValue(status);
  api.models.mockResolvedValue({ models: ["m"], message: null });
  api.run.mockResolvedValue(running);
});
afterEach(() => {
  vi.useRealTimers();
  localStorage.removeItem("cc-switch-workspace-run-selections");
});
it("backs off repeated read errors, clears stale warnings, and lets the user query immediately", async () => {
  api.run
    .mockRejectedValueOnce(new Error("offline"))
    .mockRejectedValueOnce(new Error("offline"))
    .mockResolvedValue(finished);
  await mount();
  await tick(2000);
  expect(api.run).toHaveBeenCalledTimes(1);
  expect(button("检查并应用")).toBeDisabled();
  await tick(1000);
  expect(api.run).toHaveBeenCalledTimes(2);
  await tick(3000);
  expect(api.run).toHaveBeenCalledTimes(2);
  await act(async () => {
    fireEvent.click(button("立即查询"));
  });
  expect(api.run).toHaveBeenCalledTimes(3);
  expect(api.activate).not.toHaveBeenCalled();
  expect(screen.queryByRole("alert")).not.toBeInTheDocument();
  expect(screen.queryByText(/自动重试/)).not.toBeInTheDocument();
  expect(button("检查并应用")).toBeEnabled();
  await tick(10000);
  expect(api.run).toHaveBeenCalledTimes(3);
});
it("does not overlap slow reads, releases a timed-out read and ignores a late reply", async () => {
  let resolve!: (r: ActivationRun) => void;
  api.run
    .mockReturnValueOnce(
      new Promise((r) => {
        resolve = r;
      }),
    )
    .mockResolvedValue(finished);
  await mount();
  await tick(5000);
  expect(api.run).toHaveBeenCalledTimes(1);
  expect(screen.getByText(/已等待 5 秒/)).toBeInTheDocument();
  await tick(1000);
  expect(screen.getByText(/查询超时/)).toBeInTheDocument();
  await act(async () => {
    fireEvent.click(button("立即查询"));
  });
  await act(async () => resolve(running));
  expect(screen.getByText(/最近一次操作/)).toHaveTextContent("已完成");
  expect(api.status).toHaveBeenCalledTimes(2);
});
it("rejects a different operation or revision and never unlocks on missing evidence", async () => {
  api.run
    .mockResolvedValueOnce({ ...finished, operationId: "other" })
    .mockResolvedValueOnce({ ...finished, revision: 2 })
    .mockResolvedValueOnce(null)
    .mockResolvedValue(finished);
  await mount();
  await tick(1000);
  for (let i = 0; i < 3; i++) {
    expect(button("检查并应用")).toBeDisabled();
    await act(async () => {
      fireEvent.click(button("立即查询"));
    });
  }
  expect(button("检查并应用")).toBeEnabled();
});
it("recovers a hung card activation from the journal without late automatic launch or duplicate apply", async () => {
  let resolve!: (r: ActivationRun) => void;
  api.status.mockResolvedValue({ ...status, runs: [] });
  api.activate.mockReturnValue(
    new Promise((r) => {
      resolve = r;
    }),
  );
  api.run.mockImplementation(async (operationId) => ({
    ...finished,
    operationId,
  }));
  await mount();
  fireEvent.change(screen.getByLabelText("Codex模型"), {
    target: { value: "new-model" },
  });
  fireEvent.click(button("打开 Codex"));
  expect(api.activate).toHaveBeenCalledTimes(1);
  await tick(2000);
  expect(button("检查并应用")).toBeEnabled();
  const id = api.activate.mock.calls[0][0];
  await act(async () => resolve({ ...running, operationId: id }));
  expect(screen.getByText(/最近一次操作/)).toHaveTextContent("已完成");
  expect(api.launch).not.toHaveBeenCalled();
  expect(api.status).toHaveBeenCalledTimes(2);
});
it("times out a final status read, blocks stale launches and retries only the status read", async () => {
  api.status
    .mockResolvedValueOnce(status)
    .mockReturnValueOnce(new Promise(() => {}))
    .mockResolvedValue({ ...status, runs: [finished] });
  api.run.mockResolvedValue(finished);
  await mount();
  await tick(11000);
  expect(button("检查并应用")).toBeDisabled();
  await act(async () => {
    fireEvent.click(button("重新读取状态"));
  });
  expect(button("检查并应用")).toBeEnabled();
  expect(api.activate).not.toHaveBeenCalled();
  expect(api.status).toHaveBeenCalledTimes(3);
});

it.each(["running", "needs_recovery"] as const)(
  "keeps incomplete recovery locked after a lost reply and a %s lookup",
  async (state) => {
    api.status.mockResolvedValue({ ...status, runs: [] });
    api.activate.mockRejectedValue(new Error("IPC lost"));
    api.run
      .mockImplementationOnce(async (operationId) => ({
        ...running,
        state,
        operationId,
      }))
      .mockImplementationOnce(async (operationId) => ({
        ...running,
        state: "needs_recovery",
        operationId,
      }))
      .mockImplementation(async (operationId) => ({
        ...finished,
        state: "needs_recovery",
        operationId,
      }));
    await mount();
    await act(async () => {
      fireEvent.click(button("检查并应用"));
    });
    expect(button("检查并应用")).toBeDisabled();
    await tick(1000);
    expect(button("检查并应用")).toBeDisabled();
    await tick(1000);
    expect(button("检查并应用")).toBeEnabled();
    expect(api.status).toHaveBeenCalledTimes(2);
  },
);
it("recovers a rejected activation after an unavailable journal and a fresh missing record", async () => {
  api.status.mockResolvedValue({ ...status, runs: [] });
  api.activate.mockRejectedValue(new Error("OPERATION_EXPIRED"));
  api.run.mockRejectedValueOnce(new Error("offline")).mockResolvedValue(null);
  await mount();
  await act(async () => {
    fireEvent.click(button("检查并应用"));
  });
  expect(button("检查并应用")).toBeDisabled();
  await tick(1000);
  expect(button("检查并应用")).toBeEnabled();
  expect(api.status).toHaveBeenCalledTimes(2);
  expect(api.activate).toHaveBeenCalledTimes(1);
});
it("allows the card's normal launch if the direct reply follows a matching journal by milliseconds", async () => {
  const applied = {
    ...status,
    runs: [],
    clients: [{ ...status.clients[0], modelId: "new-model" }],
  };
  api.status
    .mockResolvedValueOnce({ ...status, runs: [] })
    .mockResolvedValue(applied);
  api.activate.mockImplementation(
    (operationId) =>
      new Promise((resolve) =>
        setTimeout(() => resolve({ ...finished, operationId }), 1050),
      ),
  );
  api.run.mockImplementation(async (operationId) => ({
    ...finished,
    operationId,
  }));
  api.launch.mockResolvedValue({
    appId: "codex",
    launched: true,
    message: "requested",
  });
  await mount();
  fireEvent.change(screen.getByLabelText("Codex模型"), {
    target: { value: "new-model" },
  });
  fireEvent.click(button("打开 Codex"));
  await tick(2000);
  expect(api.launch).toHaveBeenCalledTimes(1);
});
it("never releases an apply using a missing record from before the rejection", async () => {
  let reject!: (e: Error) => void;
  let resolve!: (result: null) => void;
  api.status.mockResolvedValue({ ...status, runs: [] });
  api.activate.mockReturnValue(
    new Promise((_, r) => {
      reject = r;
    }),
  );
  api.run
    .mockReturnValueOnce(
      new Promise((r) => {
        resolve = r;
      }),
    )
    .mockImplementation(async (operationId) => ({ ...finished, operationId }));
  await mount();
  fireEvent.click(button("检查并应用"));
  await tick(1000);
  await act(async () => reject(new Error("IPC lost")));
  await act(async () => resolve(null));
  expect(button("检查并应用")).toBeDisabled();
  await tick(2500);
  expect(button("检查并应用")).toBeEnabled();
  expect(screen.getByText(/最近一次操作/)).toHaveTextContent("已完成");
});
