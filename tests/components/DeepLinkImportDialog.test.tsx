import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { DeepLinkImportDialog } from "@/components/DeepLinkImportDialog";
import { toast } from "sonner";
import { deeplinkApi } from "@/lib/api/deeplink";
import { workspaceApi } from "@/lib/api/workspace";
import { emitTauriEvent } from "../msw/tauriMocks";

vi.mock("@/components/ui/dialog", () => ({
  Dialog: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
  DialogContent: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
  DialogHeader: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
  DialogTitle: ({ children }: { children: React.ReactNode }) => (
    <h1>{children}</h1>
  ),
  DialogDescription: ({ children }: { children: React.ReactNode }) => (
    <p>{children}</p>
  ),
  DialogFooter: ({ children }: { children: React.ReactNode }) => (
    <div>{children}</div>
  ),
}));

const Wrapper = ({ children }: { children: React.ReactNode }) => (
  <QueryClientProvider client={new QueryClient()}>
    {children}
  </QueryClientProvider>
);

describe("DeepLinkImportDialog", () => {
  it("ignores legacy usage params carried by a provider link", async () => {
    // Usage queries were removed (trim v4 S2): the backend drops usage* params,
    // so the dialog must not show a usage section either.
    render(<DeepLinkImportDialog />, { wrapper: Wrapper });

    act(() => {
      emitTauriEvent("deeplink-import", {
        version: "v1",
        resource: "provider",
        app: "claude",
        name: "Test Provider",
        homepage: "https://example.com",
        endpoint: "https://api.example.com",
        apiKey: "sk-provider-key",
        usageEnabled: true,
        usageScript: btoa("console.log('usage');"),
        usageAccessToken: "pat-secret-token",
        usageUserId: "user-12345",
      });
    });

    await waitFor(() => {
      expect(screen.getByText("Test Provider")).toBeInTheDocument();
    });

    expect(screen.queryByText("用量访问令牌")).not.toBeInTheDocument();
    expect(screen.queryByText("用量用户 ID")).not.toBeInTheDocument();
    expect(screen.queryByText("user-12345")).not.toBeInTheDocument();
    expect(screen.queryByText("脚本代码")).not.toBeInTheDocument();
  });
});

it("warns when the provider was imported but the workspace rejects its endpoint", async () => {
  const imported = vi
    .spyOn(deeplinkApi, "importFromDeeplink")
    .mockResolvedValue({ type: "provider", id: "imported" });
  const save = vi
    .spyOn(workspaceApi, "save")
    .mockRejectedValue(new Error("invalid base URL"));
  const warning = vi.spyOn(toast, "warning").mockReturnValue("warning");
  const success = vi.spyOn(toast, "success").mockReturnValue("success");
  try {
    render(<DeepLinkImportDialog />, { wrapper: Wrapper });
    act(() =>
      emitTauriEvent("deeplink-import", {
        version: "v1",
        resource: "provider",
        app: "codex",
        name: "Imported",
        endpoint: "https://example.com/v1?region=west",
        apiKey: "fixture",
      }),
    );
    fireEvent.click(
      await screen.findByRole("button", { name: "deeplink.import" }),
    );
    await waitFor(() => expect(save).toHaveBeenCalledOnce());
    expect(imported).toHaveBeenCalledOnce();
    await waitFor(() => expect(warning).toHaveBeenCalledOnce());
    expect(success).not.toHaveBeenCalled();
  } finally {
    vi.restoreAllMocks();
  }
});
