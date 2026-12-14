import { useEffect, useRef, useState } from "react";
import {
  FolderOpen,
  Monitor,
  Moon,
  SlidersHorizontal,
  Sun,
} from "lucide-react";
import { Button } from "@/components/ui/button";
import {
  Dialog,
  DialogContent,
  DialogDescription,
  DialogHeader,
  DialogTitle,
} from "@/components/ui/dialog";
import { useOptionalTheme } from "@/components/theme-provider";
import { boundedRead } from "./boundedRead";
import { settingsApi } from "@/lib/api/settings";

type ThemeChoice = "system" | "light" | "dark";

const labels = {
  minimizeToTrayOnClose: "关闭时最小化到托盘",
  autoLaunch: "登录时自动启动",
  silentStartup: "静默启动",
};
type Preference = keyof typeof labels;
type Preferences = Partial<Record<Preference, boolean>>;

async function readPreferences(): Promise<Preferences> {
  const [settings, autoLaunch] = await Promise.allSettled([
    boundedRead(settingsApi.get()),
    boundedRead(settingsApi.getAutoLaunchStatus()),
  ]);
  return {
    ...(settings.status === "fulfilled" && settings.value
      ? {
          minimizeToTrayOnClose: settings.value.minimizeToTrayOnClose ?? true,
          silentStartup: Boolean(settings.value.silentStartup),
        }
      : {}),
    ...(autoLaunch.status === "fulfilled" &&
    typeof autoLaunch.value === "boolean"
      ? { autoLaunch: autoLaunch.value }
      : {}),
  };
}

export function WorkspacePreferencesDialog({
  disabled = false,
}: {
  disabled?: boolean;
}) {
  const themeContext = useOptionalTheme();
  const [open, setOpen] = useState(false);
  const [fallbackTheme, setFallbackTheme] = useState<ThemeChoice>(() => {
    try {
      const saved = localStorage.getItem("cc-switch-theme");
      if (saved === "light" || saved === "dark" || saved === "system") {
        return saved;
      }
    } catch {
      // Ignore storage access errors
    }
    return "system";
  });
  const activeTheme: ThemeChoice = themeContext?.theme ?? fallbackTheme;

  const [preferences, setPreferences] = useState<Preferences | null>(null);
  const [savingPref, setSavingPref] = useState(false);
  const [saveError, setSaveError] = useState<string | null>(null);
  const [folderStatus, setFolderStatus] = useState<
    "idle" | "opening" | "failed"
  >("idle");
  const session = useRef(0);
  const changeOpen = (next: boolean) => {
    if (!next) {
      session.current += 1;
      setPreferences(null);
      setSaveError(null);
      setFolderStatus("idle");
    }
    setOpen(next);
  };

  // A previous dialog may still be saving. Read only after its write settles.
  useEffect(() => {
    if (!open || preferences || savingPref) return;
    let cancelled = false;
    void readPreferences().then((next) => {
      if (!cancelled) setPreferences(next);
    });
    return () => {
      cancelled = true;
    };
  }, [open, preferences, savingPref]);

  const selectTheme = (next: ThemeChoice) => {
    if (themeContext) {
      themeContext.setTheme(next);
      return;
    }
    setFallbackTheme(next);
    try {
      localStorage.setItem("cc-switch-theme", next);
    } catch {
      // Ignore storage errors
    }
    const root = document.documentElement;
    root.classList.remove("light", "dark");
    if (next === "system") {
      const prefersDark =
        typeof window.matchMedia === "function" &&
        window.matchMedia("(prefers-color-scheme: dark)").matches;
      root.classList.add(prefersDark ? "dark" : "light");
    } else {
      root.classList.add(next);
    }
  };

  const updatePreference = async (field: Preference, checked: boolean) => {
    if (!preferences || preferences[field] === undefined || savingPref) return;
    const started = session.current;
    setSaveError(null);
    setPreferences({ ...preferences, [field]: checked });
    setSavingPref(true);
    try {
      if (field === "autoLaunch") {
        if (!(await settingsApi.setAutoLaunch(checked))) {
          throw new Error("Auto-launch update was not confirmed");
        }
      } else {
        await settingsApi.setWindowPreference(field, checked);
      }
    } catch {
      if (started === session.current) {
        setPreferences(preferences);
        setSaveError(
          `「${labels[field]}」保存失败，已恢复原值。请再次切换重试。`,
        );
      }
    } finally {
      setSavingPref(false);
    }
  };

  const openFolder = async () => {
    const started = session.current;
    setFolderStatus("opening");
    try {
      await settingsApi.openAppConfigFolder();
      if (started === session.current) setFolderStatus("idle");
    } catch {
      if (started === session.current) setFolderStatus("failed");
    }
  };

  const unavailable = preferences
    ? [
        preferences.minimizeToTrayOnClose === undefined && "窗口偏好",
        preferences.autoLaunch === undefined && "自动启动状态",
      ]
        .filter(Boolean)
        .join("和")
    : "";

  return (
    <>
      <Button
        type="button"
        variant="outline"
        size="sm"
        data-tauri-no-drag
        disabled={disabled}
        aria-label="界面与系统偏好"
        onClick={() => setOpen(true)}
        className="shrink-0 gap-1.5"
      >
        <SlidersHorizontal aria-hidden="true" className="h-3.5 w-3.5" />
        偏好设置
      </Button>

      <Dialog open={open} onOpenChange={changeOpen}>
        <DialogContent aria-label="界面与系统偏好" className="sm:max-w-[440px]">
          <DialogHeader className="text-left sm:text-left">
            <DialogTitle>界面与系统偏好</DialogTitle>
            <DialogDescription>
              调整外观主题、窗口关闭驻留方式与日志目录。
            </DialogDescription>
          </DialogHeader>

          <div className="space-y-4 overflow-y-auto px-6 py-4 text-sm">
            <div className="space-y-2">
              <div className="font-medium">外观主题</div>
              <div className="grid grid-cols-3 gap-2">
                {(
                  [
                    { id: "system", label: "跟随系统", Icon: Monitor },
                    { id: "light", label: "浅色", Icon: Sun },
                    { id: "dark", label: "深色", Icon: Moon },
                  ] as const
                ).map(({ id, label, Icon }) => {
                  const selected = activeTheme === id;
                  return (
                    <button
                      key={id}
                      type="button"
                      aria-pressed={selected}
                      onClick={() => selectTheme(id)}
                      className={`flex items-center justify-center gap-1.5 rounded-lg border px-3 py-2 text-xs font-medium transition-colors ${
                        selected
                          ? "border-blue-600 bg-blue-50 text-blue-700 dark:border-blue-400 dark:bg-blue-950/50 dark:text-blue-300"
                          : "border-slate-200 bg-white text-slate-700 hover:bg-slate-50 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-300 dark:hover:bg-slate-800"
                      }`}
                    >
                      <Icon aria-hidden="true" size={14} />
                      {label}
                    </button>
                  );
                })}
              </div>
            </div>

            {!preferences && (
              <p role="status">
                {savingPref ? "正在保存偏好…" : "正在读取偏好…"}
              </p>
            )}
            {preferences && (
              <div className="space-y-3 border-t border-slate-200 pt-3 dark:border-slate-800">
                <div className="font-medium">窗口与后台运行</div>
                {unavailable && (
                  <div className="flex items-center justify-between gap-2">
                    <p
                      role="alert"
                      className="text-xs text-red-700 dark:text-red-300"
                    >
                      无法读取{unavailable}。
                    </p>
                    <Button
                      type="button"
                      variant="outline"
                      size="sm"
                      disabled={savingPref}
                      onClick={() => {
                        setPreferences(null);
                        setSaveError(null);
                      }}
                    >
                      重新读取
                    </Button>
                  </div>
                )}
                {saveError && (
                  <p
                    role="alert"
                    className="text-xs text-red-700 dark:text-red-300"
                  >
                    {saveError}
                  </p>
                )}
                {preferences.minimizeToTrayOnClose !== undefined && (
                  <label className="flex cursor-pointer items-start gap-2.5 text-xs">
                    <input
                      type="checkbox"
                      className="mt-0.5"
                      checked={preferences.minimizeToTrayOnClose}
                      disabled={savingPref}
                      onChange={(e) =>
                        void updatePreference(
                          "minimizeToTrayOnClose",
                          e.target.checked,
                        )
                      }
                    />
                    <span>
                      <span className="block font-medium text-slate-900 dark:text-slate-100">
                        关闭主窗口时最小化到系统托盘（推荐）
                      </span>
                      <span className="mt-0.5 block text-slate-500">
                        保持本地模型路由与自动降级在后台持续运行。Windows
                        右下角若未显示图标，可点击任务栏「^」展开隐藏托盘找回。
                      </span>
                    </span>
                  </label>
                )}

                {preferences.autoLaunch !== undefined && (
                  <label className="flex cursor-pointer items-start gap-2.5 text-xs">
                    <input
                      type="checkbox"
                      className="mt-0.5"
                      checked={preferences.autoLaunch}
                      disabled={savingPref}
                      onChange={(e) =>
                        void updatePreference("autoLaunch", e.target.checked)
                      }
                    />
                    <span>
                      <span className="block font-medium text-slate-900 dark:text-slate-100">
                        登录系统时自动启动
                      </span>
                      <span className="mt-0.5 block text-slate-500">
                        开机后自动准备公司模型连接。
                      </span>
                    </span>
                  </label>
                )}

                {preferences.silentStartup !== undefined && (
                  <label className="flex cursor-pointer items-start gap-2.5 text-xs">
                    <input
                      type="checkbox"
                      className="mt-0.5"
                      checked={preferences.silentStartup}
                      disabled={savingPref}
                      onChange={(e) =>
                        void updatePreference("silentStartup", e.target.checked)
                      }
                    />
                    <span>
                      <span className="block font-medium text-slate-900 dark:text-slate-100">
                        启动时静默驻留托盘（不弹出主窗口）
                      </span>
                    </span>
                  </label>
                )}
              </div>
            )}

            {folderStatus === "failed" && (
              <p
                role="alert"
                className="text-xs text-red-700 dark:text-red-300"
              >
                无法打开配置与日志目录，请检查目录权限后重试。
              </p>
            )}
            <div className="flex items-center justify-between border-t border-slate-200 pt-3 dark:border-slate-800">
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="gap-1.5"
                disabled={folderStatus === "opening"}
                onClick={() => void openFolder()}
              >
                <FolderOpen aria-hidden="true" className="h-3.5 w-3.5" />
                打开配置与日志目录
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={() => changeOpen(false)}
              >
                完成
              </Button>
            </div>
          </div>
        </DialogContent>
      </Dialog>
    </>
  );
}
