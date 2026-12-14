import { act, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { beforeEach, describe, expect, it, vi } from "vitest";
import { WorkspaceReliability } from "@/components/workspace/WorkspaceReliability";
import { workspaceApi, type WorkspaceClientStatus } from "@/lib/api/workspace";
vi.mock("@/lib/api/workspace", () => ({
  workspaceApi: { reliability: vi.fn() },
}));
const client: WorkspaceClientStatus = {
  appId: "codex",
  installed: true,
  version: null,
  state: "configured",
  modelId: "main",
  connectionId: "a",
  appliedRevision: 1,
  actions: [],
  message: null,
  modelFallbackPolicy: {
    enabled: true,
    chains: [{ primaryModel: "main", fallbackModels: ["backup"] }],
  },
};
const record = {
  id: 1,
  appId: "codex",
  connectionId: "a",
  revision: 1,
  providerId: "p",
  fromModel: "main",
  toModel: "backup",
  occurredAt: "2026-11-12T08:00:00Z",
  kind: "fallback",
  reason: "priority_route_unavailable",
  outcome: "response_started",
} as const;
const api = vi.mocked(workspaceApi);
beforeEach(() => {
  api.reliability.mockReset();
  api.reliability.mockResolvedValue({ records: [] });
});
describe("workspace reliability panel", () => {
  it.each(["not_installed", "not_configured"] as const)(
    "keeps an old binding unconfirmed for %s instead of claiming active fallback",
    async (state) => {
      render(<WorkspaceReliability client={{ ...client, state }} />);
      expect(screen.getByText("上次备用配置（待确认）")).toBeInTheDocument();
      expect(screen.queryByText("自动备用已开启")).not.toBeInTheDocument();
      expect(screen.getByText(/上次记录顺序：/)).toBeInTheDocument();
      await screen.findByText("暂无路由记录");
    },
  );
  it.each([
    ["main", " main "],
    [" main ", "main"],
  ])(
    "matches model %s to chain %s using the backend's trimmed identity",
    async (modelId, primaryModel) => {
      render(
        <WorkspaceReliability
          client={{
            ...client,
            modelId,
            modelFallbackPolicy: {
              enabled: true,
              chains: [{ primaryModel, fallbackModels: ["backup"] }],
            },
          }}
        />,
      );
      expect(screen.getByText("自动备用已开启")).toBeInTheDocument();
      await screen.findByText("暂无路由记录");
    },
  );

  it.each([true, false])(
    "marks unconfirmed bindings without claiming protection",
    async (uncertain) => {
      render(
        <WorkspaceReliability
          client={{
            ...client,
            state: uncertain ? "configured" : "needs_repair",
          }}
          uncertain={uncertain}
        />,
      );
      expect(screen.getByText("上次备用配置（待确认）")).toBeInTheDocument();
      expect(screen.queryByText("自动备用已开启")).not.toBeInTheDocument();
      await screen.findByText("暂无路由记录");
    },
  );
  it("shows applied protection and does not invent health without traffic", async () => {
    render(<WorkspaceReliability client={client} />);
    expect(screen.getByText("自动备用已开启")).toBeInTheDocument();
    await screen.findByText("暂无路由记录");
    expect(api.reliability).toHaveBeenCalledWith("codex", "a", 1, null);
    expect(screen.queryByText("运行正常")).not.toBeInTheDocument();
  });
  it("shows accepted fallback response and history without claiming full success", async () => {
    api.reliability.mockResolvedValue({ records: [record] });
    render(<WorkspaceReliability client={client} />);
    await screen.findByText("最近响应来自备用模型：backup");
    await userEvent.click(screen.getByText("最近路由记录（1）"));
    expect(
      screen.getByText("优先路由不可用或暂缓，已选择备用模型"),
    ).toBeInTheDocument();
    expect(screen.getByText(/不代表完整任务成功/)).toBeInTheDocument();
  });
  it("refreshes primary evidence and recovers from read errors", async () => {
    api.reliability.mockRejectedValueOnce(new Error("secret must not display"));
    render(<WorkspaceReliability client={client} />);
    await screen.findByText("路由记录读取失败");
    expect(screen.queryByText(/secret/)).not.toBeInTheDocument();
    api.reliability.mockResolvedValue({
      records: [
        {
          ...record,
          id: 2,
          kind: "primary",
          reason: "primary_response",
          toModel: "main",
        },
      ],
    });
    await userEvent.click(screen.getByRole("button", { name: "刷新路由记录" }));
    await screen.findByText("最近响应来自主模型：main");
  });
  it("does not fetch an unconfigured binding", () => {
    render(
      <WorkspaceReliability
        client={{ ...client, connectionId: null, appliedRevision: null }}
      />,
    );
    expect(screen.getByText("应用配置后查看自动备用状态")).toBeInTheDocument();
    expect(api.reliability).not.toHaveBeenCalled();
  });
  it("discards late responses after changing binding", async () => {
    let resolve!: (value: { records: (typeof record)[] }) => void;
    api.reliability.mockReturnValueOnce(
      new Promise((done) => {
        resolve = done;
      }),
    );
    const view = render(<WorkspaceReliability client={client} />);
    view.rerender(
      <WorkspaceReliability
        client={{ ...client, connectionId: "b", appliedRevision: 2 }}
      />,
    );
    await screen.findByText("暂无路由记录");
    await act(async () => resolve({ records: [record] }));
    expect(screen.queryByText(/最近响应来自备用/)).not.toBeInTheDocument();
  });
  it("labels the last empty snapshot when a subsequent read fails", async () => {
    api.reliability.mockResolvedValueOnce({ records: [], events: [] });
    api.reliability.mockRejectedValue(new Error("fixture"));
    render(<WorkspaceReliability client={client} />);
    await screen.findByText("暂无路由记录");
    await userEvent.click(screen.getByRole("button", { name: "刷新路由记录" }));
    expect(
      await screen.findByText("路由记录读取失败；上次读取时暂无路由记录"),
    ).toBeVisible();
  });

  it("keeps the stale label during a pending retry and clears it only when fresh evidence arrives", async () => {
    api.reliability.mockResolvedValueOnce({ records: [record] });
    api.reliability.mockRejectedValueOnce(new Error("offline"));
    let complete!: (result: { records: never[]; events: never[] }) => void;
    api.reliability.mockReturnValueOnce(
      new Promise((resolve) => {
        complete = resolve;
      }),
    );
    render(<WorkspaceReliability client={client} />);
    await screen.findByText("最近响应来自备用模型：backup");
    const refresh = screen.getByRole("button", { name: "刷新路由记录" });
    await userEvent.click(refresh);
    const stale = "路由记录读取失败；下方为上次读取结果";
    await screen.findByText(stale);
    await userEvent.click(refresh);
    expect(refresh).toBeDisabled();
    expect(screen.getByText(stale)).toBeVisible();
    expect(screen.getByText("最近响应来自备用模型：backup")).toBeVisible();
    await act(async () => complete({ records: [], events: [] }));
    await screen.findByText("暂无路由记录");
    expect(screen.queryByText(stale)).not.toBeInTheDocument();
  });

  it("keeps previous evidence explicitly stale if refresh fails", async () => {
    api.reliability.mockResolvedValueOnce({ records: [record] });
    render(
      <WorkspaceReliability
        client={{ ...client, modelFallbackPolicy: null }}
      />,
    );
    await screen.findByText("最近响应来自备用模型：backup");
    expect(screen.getByText("自动备用未开启")).toBeInTheDocument();
    api.reliability.mockRejectedValue(new Error("offline"));
    await userEvent.click(screen.getByRole("button", { name: "刷新路由记录" }));
    await screen.findByText("路由记录读取失败；下方为上次读取结果");
  });
});

const failedRequest = {
  type: "request",
  id: 3,
  requestId: 1,
  occurredAt: "2026-11-12T09:01:00Z",
  primaryModel: "main",
  responseModel: null,
  result: "no_response",
  cause: "timeout",
  lastFailure: "model_rejected",
  stop: "exhausted",
  sent: 2,
  skipped: 0,
  omitted: 0,
  steps: [],
  allCandidatesFailed: true,
} as const;
const failed = {
  ...failedRequest,
  steps: [
    { model: "main", tier: 0, disposition: "failed", cause: "timeout" },
    {
      model: "backup",
      tier: 1,
      disposition: "failed",
      cause: "model_rejected",
    },
  ],
} satisfies import("@/lib/api/workspace").RouteRequest;

describe("request and latency evidence", () => {
  it("presents the terminal failure, its action, and older response independently of a newer transition", async () => {
    const edit = vi.fn();
    api.reliability.mockResolvedValue({
      records: [record],
      events: [
        {
          type: "transition",
          id: 4,
          occurredAt: "2026-11-12T09:02:00Z",
          model: "main",
          profile: "streaming_reasoning",
          change: "priority_restored",
          cause: null,
        },
        failed,
        {
          ...failed,
          id: 1,
          requestId: 12,
          result: "fallback_response",
          steps: [
            {
              model: "backup",
              tier: 1,
              disposition: "response_started",
              cause: null,
            },
          ],
          responseModel: "backup",
          stop: null,
          allCandidatesFailed: false,
        },
      ],
    });
    render(<WorkspaceReliability client={client} onEdit={edit} />);
    await screen.findByText("最近请求未取得响应");
    expect(screen.getByText(/主备均已尝试并失败/)).toBeVisible();
    expect(
      screen.getByText(/main（流式推理路由）已退出延迟冷却/),
    ).toBeVisible();
    await userEvent.click(screen.getByRole("button", { name: "查看模型配置" }));
    expect(edit).toHaveBeenCalledOnce();
    await userEvent.click(screen.getByText("查看路由详情"));
    expect(await screen.findByText("备用模型 backup 已开始响应")).toBeVisible();
    expect(screen.getByText(/main 请求失败：等待响应超时/)).toBeVisible();
    expect(screen.getByText(/backup 请求失败：模型被拒绝/)).toBeVisible();
  });

  it.each([
    ["budget", "timeout", "已到达请求时间预算", "打开诊断"],
    ["all_deferred", "cooldown", "所有候选路由均已暂缓", "稍后在原客户端重试"],
    ["request_stopped", "unknown", "请求已提前终止", "打开诊断"],
  ] as const)(
    "distinguishes %s from fully attempted failure",
    async (stop, cause, reason, action) => {
      const diagnose = vi.fn();
      api.reliability.mockResolvedValue({
        records: [],
        events: [
          {
            ...failed,
            stop,
            cause,
            lastFailure: null,
            allCandidatesFailed: false,
          },
        ],
      });
      render(<WorkspaceReliability client={client} onDiagnose={diagnose} />);
      await screen.findByText("最近请求未取得响应");
      expect(screen.getByText(new RegExp(reason))).toBeVisible();
      expect(screen.queryByText(/主备均已尝试并失败/)).not.toBeInTheDocument();
      expect(screen.getByText(action)).toBeVisible();
      if (action === "打开诊断") {
        await userEvent.click(screen.getByRole("button", { name: action }));
        expect(diagnose).toHaveBeenCalledOnce();
      }
    },
  );

  it("keeps a cancelled request neutral and retains it on refresh failure even without accepted records", async () => {
    api.reliability.mockResolvedValueOnce({
      records: [],
      events: [{ ...failed, result: "cancelled" }],
    });
    api.reliability.mockRejectedValue(new Error("fixture"));
    render(<WorkspaceReliability client={client} />);
    await screen.findByText("最近请求已由客户端取消");
    expect(screen.queryByText("打开诊断")).not.toBeInTheDocument();
    await userEvent.click(screen.getByRole("button", { name: "刷新路由记录" }));
    expect(
      await screen.findByText("路由记录读取失败；下方为上次读取结果"),
    ).toBeVisible();
  });

  it("keeps unconfirmed evidence historical without advising action on an unconfirmed binding", async () => {
    api.reliability.mockResolvedValueOnce({ records: [], events: [failed] });
    render(
      <WorkspaceReliability
        client={client}
        uncertain
        onEdit={vi.fn()}
        onDiagnose={vi.fn()}
      />,
    );
    await screen.findByText("上次绑定的请求未取得响应");
    expect(screen.queryByText("最近请求未取得响应")).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "查看模型配置" }),
    ).not.toBeInTheDocument();
    expect(
      screen.queryByRole("button", { name: "打开诊断" }),
    ).not.toBeInTheDocument();
  });

  it("removes prior data synchronously on a binding round trip even when both new reads are pending", async () => {
    api.reliability.mockResolvedValueOnce({ records: [], events: [failed] });
    api.reliability.mockImplementation(() => new Promise(() => {}));
    const view = render(<WorkspaceReliability client={client} />);
    await screen.findByText("最近请求未取得响应");
    view.rerender(
      <WorkspaceReliability client={{ ...client, connectionId: "b" }} />,
    );
    expect(screen.queryByText("最近请求未取得响应")).not.toBeInTheDocument();
    view.rerender(<WorkspaceReliability client={client} />);
    expect(screen.queryByText("最近请求未取得响应")).not.toBeInTheDocument();
  });

  it("invalidates old results when reapplying the same connection revision", async () => {
    let resolve!: (value: {
      records: never[];
      events: (typeof failed)[];
    }) => void;
    api.reliability.mockReturnValueOnce(
      new Promise((done) => {
        resolve = done;
      }),
    );
    const view = render(
      <WorkspaceReliability
        client={{ ...client, restoreOperationId: "first" }}
      />,
    );
    view.rerender(
      <WorkspaceReliability
        client={{ ...client, restoreOperationId: "second" }}
      />,
    );
    await screen.findByText("暂无路由记录");
    await act(async () => resolve({ records: [], events: [failed] }));
    expect(screen.queryByText("最近请求未取得响应")).not.toBeInTheDocument();
  });
});
