import { beforeEach, describe, expect, it, vi } from "vitest";
import { failoverApi } from "@/lib/api/failover";

const invokeMock = vi.fn();

vi.mock("@tauri-apps/api/core", () => ({
  invoke: (...args: unknown[]) => invokeMock(...args),
}));

describe("model fallback failover API", () => {
  beforeEach(() => invokeMock.mockReset());

  it("uses camelCase invoke parameters for health and reset", async () => {
    invokeMock.mockResolvedValue(undefined);

    await failoverApi.getModelRouteHealth("provider-1", "claude", "model-a");
    await failoverApi.resetModelRouteHealth("provider-1", "claude", "model-a");

    expect(invokeMock).toHaveBeenNthCalledWith(1, "get_model_route_health", {
      providerId: "provider-1",
      appType: "claude",
      modelId: "model-a",
    });
    expect(invokeMock).toHaveBeenNthCalledWith(2, "reset_model_route_health", {
      providerId: "provider-1",
      appType: "claude",
      modelId: "model-a",
    });
  });
});
