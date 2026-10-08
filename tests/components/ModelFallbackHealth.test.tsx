import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  ModelFallbackHealth,
  ModelFallbackHealthRow,
} from "@/components/providers/ModelFallbackHealth";

const resetMutate = vi.fn();
let health: {
  providerId: string;
  appType: string;
  modelId: string;
  isHealthy: boolean;
  consecutiveFailures: number;
  lastSuccessAt: string | null;
  lastFailureAt: string | null;
  lastError: string | null;
  updatedAt: string;
} = {
  providerId: "provider-1",
  appType: "claude",
  modelId: "model-a",
  isHealthy: true,
  consecutiveFailures: 0,
  lastSuccessAt: "2026-08-27T01:00:00Z",
  lastFailureAt: null,
  lastError: null,
  updatedAt: "2026-08-27T01:00:00Z",
};

vi.mock("@/lib/query/failover", () => ({
  useModelRouteHealth: () => ({ data: health }),
  useResetModelRouteHealth: () => ({ mutate: resetMutate, isPending: false }),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({
    // 带插值参数的调用没有字符串兜底，回落到 key 本身以便断言。
    t: (key: string, fallback?: unknown) =>
      typeof fallback === "string" ? fallback : key,
  }),
}));

describe("ModelFallbackHealthRow", () => {
  it.each([
    [{ isHealthy: true, consecutiveFailures: 0 }, "Healthy"],
    [{ isHealthy: true, consecutiveFailures: 2 }, "Degraded"],
    [{ isHealthy: false, consecutiveFailures: 3 }, "Circuit Open"],
  ])("renders the three health states", (patch, label) => {
    health = { ...health, ...patch };
    render(
      <ModelFallbackHealthRow
        providerId="provider-1"
        appType="claude"
        modelId="model-a"
      />,
    );
    expect(screen.getByText(label)).toBeInTheDocument();
  });

  it("shows details and resets only its model", () => {
    health = {
      ...health,
      isHealthy: false,
      consecutiveFailures: 3,
      lastError: "rate limited",
    };
    render(
      <ModelFallbackHealthRow
        providerId="provider-1"
        appType="claude"
        modelId="model-a"
      />,
    );
    expect(screen.getByText("rate limited")).toBeInTheDocument();
    fireEvent.click(screen.getByRole("button", { name: "Reset model health" }));
    expect(resetMutate).toHaveBeenCalledWith({
      providerId: "provider-1",
      appType: "claude",
      modelId: "model-a",
    });
  });
});

describe("ModelFallbackHealth", () => {
  /// 真正在跑的出站模型必须出现在健康列表里；只渲染阶梯模型会让
  /// "一屏绿灯、底下连续失败" 的静默失效完全看不见。
  it("lists the outbound model alongside the ladder models", () => {
    render(
      <ModelFallbackHealth
        providerId="provider-1"
        appType="codex"
        models={["glm-5.4", "glm-5.3", "gpt-5.6-sol"]}
      />,
    );
    for (const model of ["glm-5.4", "glm-5.3", "gpt-5.6-sol"]) {
      expect(screen.getByText(model)).toBeInTheDocument();
    }
    expect(
      screen.queryByText("modelFallbackHealth.ladderMismatch"),
    ).not.toBeInTheDocument();
  });

  it("warns when the outbound model matches no primary model", () => {
    render(
      <ModelFallbackHealth
        providerId="provider-1"
        appType="codex"
        models={["glm-5.4", "glm-5.3"]}
        mismatchModels={["glm-5.4"]}
      />,
    );
    expect(
      screen.getByText("modelFallbackHealth.ladderMismatch"),
    ).toBeInTheDocument();
  });
});
