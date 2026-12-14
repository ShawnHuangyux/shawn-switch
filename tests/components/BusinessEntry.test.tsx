import { act, render, screen } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { describe, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { emitTauriEvent } from "../msw/tauriMocks";
const workspaceRender = vi.hoisted(() => vi.fn());
// Verify the production App's routing, without mounting the expert application.
vi.mock("@/components/workspace/BusinessWorkspace", () => ({
  BusinessWorkspace: (props: { onAdvanced?: () => void }) => {
    workspaceRender(props);
    return <h1>公司连接工作台</h1>;
  },
}));
vi.mock("@/lib/api/workspace", () => ({ workspaceApi: {} }));
import App from "@/App";

describe("business default entry", () => {
  it("opens the focused workspace even when the legacy last-view preference is settings", () => {
    localStorage.setItem("cc-switch-last-view", "settings");
    localStorage.setItem("cc-switch-workspace-view", "legacy");
    render(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <App />
      </QueryClientProvider>,
    );
    expect(
      screen.getByRole("heading", { name: "公司连接工作台" }),
    ).toBeInTheDocument();
    expect(workspaceRender.mock.calls.at(-1)?.[0].onAdvanced).toBeUndefined();
    expect(
      screen.queryByRole("button", { name: /高级配置|高级设置/ }),
    ).not.toBeInTheDocument();
    expect(localStorage.getItem("cc-switch-last-view")).toBe("settings");
    expect(localStorage.getItem("cc-switch-workspace-view")).toBe("legacy");
  });

  it("shows model fallback warnings while the sole workspace entry is mounted and cleans up its listener", async () => {
    const warning = vi
      .spyOn(toast, "warning")
      .mockImplementation(() => "fixture-toast");
    const { unmount } = render(
      <QueryClientProvider
        client={
          new QueryClient({ defaultOptions: { queries: { retry: false } } })
        }
      >
        <App />
      </QueryClientProvider>,
    );
    const payload = {
      appType: "claude",
      providerId: "company",
      providerName: "Company",
      fromModel: "primary",
      toModel: "backup",
    };
    await act(async () => emitTauriEvent("model-fallback-applied", payload));
    expect(warning).toHaveBeenCalledTimes(1);
    unmount();
    await act(async () => emitTauriEvent("model-fallback-applied", payload));
    expect(warning).toHaveBeenCalledTimes(1);
    warning.mockRestore();
  });
});
