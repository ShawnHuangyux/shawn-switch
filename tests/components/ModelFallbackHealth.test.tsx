import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ModelFallbackHealthRow } from "@/components/providers/ModelFallbackHealth";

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
  useTranslation: () => ({ t: (_key: string, fallback: string) => fallback }),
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
