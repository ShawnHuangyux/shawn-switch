import {
  act,
  fireEvent,
  render,
  screen,
  waitFor,
} from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { WorkspacePreferencesDialog } from "@/components/workspace/WorkspacePreferencesDialog";
import { settingsApi } from "@/lib/api/settings";

vi.mock("@/lib/api/settings", () => ({
  settingsApi: {
    get: vi.fn(),
    getAutoLaunchStatus: vi.fn().mockResolvedValue(false),
    save: vi.fn(),
    setAutoLaunch: vi.fn(),
    openAppConfigFolder: vi.fn(),
    setWindowPreference: vi.fn(),
  },
}));

const api = vi.mocked(settingsApi);
const defaults = {
  showInTray: true,
  minimizeToTrayOnClose: true,
  silentStartup: false,
};

beforeEach(() => {
  vi.resetAllMocks();
  api.get.mockResolvedValue(defaults);
  api.getAutoLaunchStatus.mockResolvedValue(false);
  api.setWindowPreference.mockResolvedValue(undefined);
  api.setAutoLaunch.mockResolvedValue(true);
  api.openAppConfigFolder.mockResolvedValue(undefined);
});

function click(name: string | RegExp) {
  fireEvent.click(screen.getByRole("button", { name }));
}

function openPreferences() {
  render(<WorkspacePreferencesDialog />);
  click("界面与系统偏好");
}

function deferred<T>() {
  let resolve!: (value: T) => void;
  const promise = new Promise<T>((done) => {
    resolve = done;
  });
  return { promise, resolve };
}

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

it.each([
  ["get", /启动时静默/, /登录系统时自动启动/],
  ["getAutoLaunchStatus", /登录系统时自动启动/, /启动时静默/],
] as const)(
  "shows unknown preferences as unavailable when %s rejects and retries the read",
  async (source, unknown, available) => {
    api[source].mockRejectedValueOnce(new Error("sensitive"));
    api.getAutoLaunchStatus.mockResolvedValue(true);
    openPreferences();
    expect(await screen.findByRole("alert")).toHaveTextContent(/读取/);
    expect(screen.getByRole("alert")).not.toHaveTextContent("sensitive");
    expect(screen.queryByRole("checkbox", { name: unknown })).toBeNull();
    expect(screen.getByRole("checkbox", { name: available })).toBeEnabled();
    click(/重新读取/);
    expect(
      await screen.findByRole("checkbox", { name: /登录系统时自动启动/ }),
    ).toBeChecked();
    expect(
      await screen.findByRole("checkbox", { name: /启动时静默/ }),
    ).toBeEnabled();
    expect(screen.queryByRole("alert")).toBeNull();
  },
);

it("does not reuse a prior value or accept late results from a closed dialog", async () => {
  const pending = deferred<boolean>();
  api.getAutoLaunchStatus
    .mockResolvedValueOnce(true)
    .mockReturnValueOnce(pending.promise);
  openPreferences();
  const auto = /登录系统时自动启动/;
  expect(await screen.findByRole("checkbox", { name: auto })).toBeChecked();
  click("完成");
  click("界面与系统偏好");
  expect(screen.queryByRole("checkbox", { name: auto })).toBeNull();
  click("完成");
  click("界面与系统偏好");
  expect(await screen.findByRole("checkbox", { name: auto })).not.toBeChecked();
  await act(async () => pending.resolve(true));
  expect(screen.getByRole("checkbox", { name: auto })).not.toBeChecked();
});

it.each([
  ["setWindowPreference", /启动时静默/],
  ["setAutoLaunch", /登录系统时自动启动/],
] as const)(
  "rolls back and reports %s errors until the user retries",
  async (source, name) => {
    api[source].mockRejectedValueOnce(new Error("sensitive"));
    openPreferences();
    const checkbox = await screen.findByRole("checkbox", { name });
    fireEvent.click(checkbox);
    await waitFor(() => expect(checkbox).toBeEnabled());
    expect(checkbox).not.toBeChecked();
    expect(screen.getByRole("alert")).toHaveTextContent(/保存失败/);
    expect(screen.getByRole("alert")).not.toHaveTextContent("sensitive");
    fireEvent.click(checkbox);
    await waitFor(() => expect(checkbox).toBeEnabled());
    expect(checkbox).toBeChecked();
    expect(api[source]).toHaveBeenCalledTimes(2);
    expect(screen.queryByRole("alert")).toBeNull();
  },
);

it("rejects an unconfirmed auto-launch write", async () => {
  api.setAutoLaunch.mockResolvedValueOnce(false);
  openPreferences();
  const auto = await screen.findByRole("checkbox", {
    name: /登录系统时自动启动/,
  });
  fireEvent.click(auto);
  await waitFor(() => expect(auto).toBeEnabled());
  expect(auto).not.toBeChecked();
  expect(screen.getByRole("alert")).toHaveTextContent(/自动启动/);
});

it("waits for a pending write before reading a reopened dialog", async () => {
  const pending = deferred<void>();
  api.setWindowPreference.mockReturnValueOnce(pending.promise);
  openPreferences();
  fireEvent.click(await screen.findByRole("checkbox", { name: /启动时静默/ }));
  for (const checkbox of screen.getAllByRole("checkbox"))
    expect(checkbox).toBeDisabled();
  click("完成");
  click("界面与系统偏好");
  expect(screen.queryAllByRole("checkbox")).toHaveLength(0);
  expect(api.get).toHaveBeenCalledTimes(1);
  api.get.mockResolvedValue({ ...defaults, silentStartup: true });
  await act(async () => pending.resolve());
  expect(
    await screen.findByRole("checkbox", { name: /启动时静默/ }),
  ).toBeChecked();
  expect(api.get).toHaveBeenCalledTimes(2);
});

it("reports folder errors and allows another attempt", async () => {
  api.openAppConfigFolder.mockRejectedValueOnce(new Error("sensitive"));
  openPreferences();
  await screen.findAllByRole("checkbox");
  const folder = "打开配置与日志目录";
  click(folder);
  await waitFor(() =>
    expect(screen.getByRole("button", { name: folder })).toBeEnabled(),
  );
  expect(screen.getByRole("alert")).toHaveTextContent(/目录/);
  click(folder);
  await waitFor(() => expect(screen.queryByRole("alert")).toBeNull());
  expect(api.openAppConfigFolder).toHaveBeenCalledTimes(2);
});

it("keeps the theme available while both settings reads fail", async () => {
  api.get.mockRejectedValueOnce(new Error("read failure"));
  api.getAutoLaunchStatus.mockRejectedValueOnce(new Error("read failure"));
  const key = "cc-switch-theme";
  const priorTheme = localStorage.getItem(key);
  const priorClass = document.documentElement.className;
  try {
    localStorage.setItem(key, "light");
    openPreferences();
    await screen.findByRole("alert");
    expect(screen.queryAllByRole("checkbox")).toHaveLength(0);
    click("深色");
    expect(document.documentElement).toHaveClass("dark");
    click("跟随系统");
    expect(localStorage.getItem(key)).toBe("system");
    click("重新读取");
    const tray = await screen.findByRole("checkbox", { name: /关闭主窗口/ });
    fireEvent.click(tray);
    await waitFor(() => expect(tray).toBeEnabled());
    expect(api.setWindowPreference).toHaveBeenCalledWith(
      "minimizeToTrayOnClose",
      false,
    );
  } finally {
    document.documentElement.className = priorClass;
    if (priorTheme === null) localStorage.removeItem(key);
    else localStorage.setItem(key, priorTheme);
  }
});

it("offers a read retry when only the OS auto-launch status hangs", async () => {
  vi.useFakeTimers();
  try {
    const slow = deferred<boolean>();
    api.getAutoLaunchStatus.mockReturnValueOnce(slow.promise);
    openPreferences();
    await act(async () => {
      await vi.advanceTimersByTimeAsync(5000);
    });
    expect(screen.getByRole("alert")).toHaveTextContent("自动启动状态");
    expect(screen.getByRole("checkbox", { name: /启动时静默/ })).toBeEnabled();
    await act(async () => click("重新读取"));
    await act(async () => slow.resolve(true));
    expect(
      screen.getByRole("checkbox", { name: /登录系统时自动启动/ }),
    ).not.toBeChecked();
  } finally {
    vi.useRealTimers();
  }
});
