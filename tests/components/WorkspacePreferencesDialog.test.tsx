import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { expect, it, vi } from "vitest";
import { WorkspacePreferencesDialog } from "@/components/workspace/WorkspacePreferencesDialog";
import { settingsApi } from "@/lib/api/settings";

vi.mock("@/lib/api/settings", () => ({
  settingsApi: {
    get: vi.fn(),
    getAutoLaunchStatus: vi.fn().mockResolvedValue(false),
    save: vi.fn(),
    setWindowPreference: vi.fn(),
  },
}));

it("preserves a tray provider switch made after opening preferences", async () => {
  let persisted = { silentStartup: false, currentProviderCodex: "first" };
  vi.mocked(settingsApi.get).mockImplementation(async () => ({
    showInTray: true,
    minimizeToTrayOnClose: true,
    ...persisted,
  }));
  vi.mocked(settingsApi.save).mockImplementation(async (snapshot) => {
    persisted = {
      silentStartup: !!snapshot.silentStartup,
      currentProviderCodex: snapshot.currentProviderCodex!,
    };
    return true;
  });
  vi.mocked(settingsApi.setWindowPreference).mockImplementation(
    async (field, enabled) => {
      persisted = { ...persisted, [field]: enabled };
    },
  );

  render(<WorkspacePreferencesDialog />);
  fireEvent.click(screen.getByRole("button", { name: "界面与系统偏好" }));
  const silent = await screen.findByRole("checkbox", { name: /启动时静默/ });
  persisted = { ...persisted, currentProviderCodex: "selected-via-tray" };
  fireEvent.click(silent);

  await waitFor(() => expect(persisted.silentStartup).toBe(true));
  expect(persisted.currentProviderCodex).toBe("selected-via-tray");
});
