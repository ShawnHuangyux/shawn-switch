import { describe, expect, it } from "vitest";
import type {
  RouteCause,
  RouteRequest,
  RouteTransition,
} from "@/lib/api/workspace";
import {
  causeText,
  failurePresentation,
  requestText,
  stepText,
  transitionText,
} from "@/components/workspace/routeEventPresentation";

const failed: RouteRequest = {
  type: "request",
  id: 2,
  requestId: 1,
  occurredAt: "2026-11-12T08:00:00Z",
  primaryModel: "A",
  responseModel: null,
  result: "no_response",
  cause: null,
  lastFailure: null,
  stop: null,
  sent: 0,
  skipped: 0,
  steps: [],
  omitted: 0,
  allCandidatesFailed: false,
};
const transition: RouteTransition = {
  type: "transition",
  id: 1,
  occurredAt: failed.occurredAt,
  model: "A",
  profile: "non_streaming",
  change: "probe_progress",
  cause: null,
};

describe("route evidence wording", () => {
  it("labels levels from evidence when the same model appears in different roles", () => {
    expect(
      stepText({
        model: "B",
        tier: 2,
        disposition: "response_started",
        cause: null,
      }),
    ).toBe("备用 2 · B 已开始响应");
    expect(
      stepText({
        model: "A",
        tier: 0,
        disposition: "skipped",
        cause: "probe_in_flight",
      }),
    ).toBe("主模型 · 本次跳过 A：已有恢复探测在进行");
    expect(
      stepText({ model: null, tier: 1, disposition: "failed", cause: null }),
    ).toBe("备用 1 · 此路由 请求失败：原因待确认");
  });
  it("keeps primary success separate from the latency gate", () => {
    expect(
      requestText(
        { ...failed, result: "primary_response", responseModel: "A" },
        "最近请求",
      ),
    ).toBe("最近请求由主模型 A 响应");
    expect(transitionText(transition)).toBe("A（非流式路由）恢复探测取得进展");
    expect(
      transitionText({
        ...transition,
        profile: "streaming",
        change: "cooling_started",
        cause: "sustained_slow",
      }),
    ).toBe("A（流式路由）已进入延迟冷却 · 持续响应缓慢");
    expect(
      transitionText({
        ...transition,
        profile: "non_streaming_reasoning",
        change: "priority_restored",
      }),
    ).toBe("A（非流式推理路由）已退出延迟冷却");
  });
  it("uses the terminal cause for advice and keeps the reason for leaving the primary distinct", () => {
    const request = {
      ...failed,
      cause: "multiple_priority_routes",
      lastFailure: "model_rejected",
      stop: "exhausted",
    } as const;
    expect(causeText(request.cause)).toBe("多个优先路由不可用");
    expect(failurePresentation(request, true)).toEqual({
      reason: "候选路由已用尽 · 模型被拒绝",
      action: "edit",
    });
    expect(failurePresentation(request, false).action).toBe("diagnose");
  });
  it("safely labels unknown values from a later backend", () => {
    expect(
      causeText("https://internal.invalid?key=fixture" as RouteCause),
    ).toBe("原因待确认");
    expect(causeText("__proto__" as RouteCause)).toBe("原因待确认");
    expect(transitionText({ ...transition, profile: "private-profile" })).toBe(
      "A（该路由）恢复探测取得进展",
    );
  });
  it.each([
    ["attempt_cap", "已达到尝试次数上限"],
    ["scan_limit", "已达到候选扫描上限"],
    ["depth_limit", "已达到备用层数上限"],
  ] as const)("retains planner limit %s", (stop, label) => {
    expect(failurePresentation({ ...failed, stop }, false).reason).toContain(
      label,
    );
  });
});
