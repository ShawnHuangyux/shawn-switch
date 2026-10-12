import { render, screen } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { ProxyPanel } from "@/components/proxy/ProxyPanel";

const queueQuery = vi.hoisted(() =>
  vi.fn((app: string) => ({
    data: [{ providerId: `${app}-1`, providerName: `${app} queue provider` }],
  })),
);

vi.mock("@/lib/query/failover", () => ({
  useFailoverQueue: queueQuery,
  useProviderHealth: () => ({
    data: { is_healthy: true, consecutive_failures: 0 },
  }),
}));
vi.mock("@/lib/query/proxy", () => ({
  useProxyStatusQuery: () => ({
    data: {
      running: true,
      address: "127.0.0.1",
      port: 15721,
      active_connections: 0,
      total_requests: 0,
      success_rate: 100,
      uptime_seconds: 1,
      active_targets: [],
    },
  }),
  useProxyTakeoverStatus: () => ({ data: { claude: true, codex: true } }),
  useSetProxyTakeoverForApp: () => ({ mutateAsync: vi.fn() }),
  useGlobalProxyConfig: () => ({ data: undefined }),
  useUpdateGlobalProxyConfig: () => ({ mutateAsync: vi.fn() }),
}));

it("loads and renders queues only for managed routing apps", () => {
  render(
    <ProxyPanel
      enableLocalProxy
      onEnableLocalProxyChange={vi.fn()}
      onToggleProxy={vi.fn()}
      isProxyPending={false}
    />,
  );
  expect(new Set(queueQuery.mock.calls.map(([app]) => app))).toEqual(
    new Set(["claude", "codex"]),
  );
  expect(screen.getByText("claude queue provider")).toBeInTheDocument();
  expect(screen.getByText("codex queue provider")).toBeInTheDocument();
  expect(screen.queryByText(/Gemini|Grok Build/)).not.toBeInTheDocument();
});
