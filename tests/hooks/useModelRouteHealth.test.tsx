import type { ReactNode } from "react";
import { act, renderHook } from "@testing-library/react";
import { QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { useResetModelRouteHealth } from "@/lib/query/failover";
import { createTestQueryClient } from "../utils/testQueryClient";

const resetMock = vi.fn().mockResolvedValue(undefined);
vi.mock("@/lib/api/failover", () => ({
  failoverApi: {
    resetModelRouteHealth: (...args: unknown[]) => resetMock(...args),
  },
}));

describe("useResetModelRouteHealth", () => {
  it("invalidates only the matching model health key", async () => {
    const queryClient = createTestQueryClient();
    const invalidate = vi.spyOn(queryClient, "invalidateQueries");
    const wrapper = ({ children }: { children: ReactNode }) => (
      <QueryClientProvider client={queryClient}>{children}</QueryClientProvider>
    );
    const { result } = renderHook(() => useResetModelRouteHealth(), {
      wrapper,
    });

    await act(async () => {
      await result.current.mutateAsync({
        providerId: "provider-1",
        appType: "claude",
        modelId: "model-a",
      });
    });

    expect(resetMock).toHaveBeenCalledWith("provider-1", "claude", "model-a");
    expect(invalidate).toHaveBeenCalledWith({
      queryKey: ["modelRouteHealth", "provider-1", "claude", "model-a"],
    });
  });
});
