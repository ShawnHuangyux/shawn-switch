import { useEffect, useState } from "react";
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
import { settingsApi } from "@/lib/api/settings";
import type { Settings } from "@/types";

type ThemeChoice = "system" | "light" | "dark";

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

  const [settings, setSettings] = useState<Settings | null>(null);
  const [autoLaunch, setAutoLaunch] = useState(false);
  const [savingPref, setSavingPref] = useState(false);

  useEffect(() => {
    if (!open) return;
    let cancelled = false;
    const load = async () => {
      try {
        const [loadedSettings, autoLaunchEnabled] = await Promise.all([
          settingsApi.get(),
          settingsApi.getAutoLaunchStatus().catch(() => false),
        ]);
        if (!cancelled && loadedSettings) {
          setSettings(loadedSettings);
          setAutoLaunch(Boolean(autoLaunchEnabled));
        }
      } catch {
        // Degrade gracefully when running in mock/non-Tauri environments
      }
    };
    void load();
    return () => {
      cancelled = true;
    };
  }, [open]);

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

  const updateBooleanSetting = async (
    field: "minimizeToTrayOnClose" | "silentStartup",
    checked: boolean,
  ) => {
    if (!settings || savingPref) return;
    const nextSettings: Settings = { ...settings, [field]: checked };
    setSettings(nextSettings);
    setSavingPref(true);
    try {
      await settingsApi.setWindowPreference(field, checked);
    } catch {
      setSettings(settings);
    } finally {
      setSavingPref(false);
    }
  };

  const toggleAutoLaunch = async (checked: boolean) => {
    if (savingPref) return;
    const prev = autoLaunch;
    setAutoLaunch(checked);
    setSavingPref(true);
    try {
      await settingsApi.setAutoLaunch(checked);
    } catch {
      setAutoLaunch(prev);
    } finally {
      setSavingPref(false);
    }
  };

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

      <Dialog open={open} onOpenChange={setOpen}>
        <DialogContent aria-label="界面与系统偏好" className="sm:max-w-[440px]">
          <DialogHeader className="text-left sm:text-left">
            <DialogTitle>界面与系统偏好</DialogTitle>
            <DialogDescription>
              调整外观主题、窗口关闭驻留方式与日志目录。
            </DialogDescription>
          </DialogHeader>

          <div className="space-y-4 px-6 py-4 text-sm">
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

            {settings && (
              <div className="space-y-3 border-t border-slate-200 pt-3 dark:border-slate-800">
                <div className="font-medium">窗口与后台运行</div>
                <label className="flex cursor-pointer items-start gap-2.5 text-xs">
                  <input
                    type="checkbox"
                    className="mt-0.5"
                    checked={settings.minimizeToTrayOnClose ?? true}
                    disabled={savingPref}
                    onChange={(e) =>
                      void updateBooleanSetting(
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

                <label className="flex cursor-pointer items-start gap-2.5 text-xs">
                  <input
                    type="checkbox"
                    className="mt-0.5"
                    checked={autoLaunch}
                    disabled={savingPref}
                    onChange={(e) => void toggleAutoLaunch(e.target.checked)}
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

                <label className="flex cursor-pointer items-start gap-2.5 text-xs">
                  <input
                    type="checkbox"
                    className="mt-0.5"
                    checked={Boolean(settings.silentStartup)}
                    disabled={savingPref}
                    onChange={(e) =>
                      void updateBooleanSetting(
                        "silentStartup",
                        e.target.checked,
                      )
                    }
                  />
                  <span>
                    <span className="block font-medium text-slate-900 dark:text-slate-100">
                      启动时静默驻留托盘（不弹出主窗口）
                    </span>
                  </span>
                </label>
              </div>
            )}

            <div className="flex items-center justify-between border-t border-slate-200 pt-3 dark:border-slate-800">
              <Button
                type="button"
                variant="outline"
                size="sm"
                className="gap-1.5"
                onClick={() => void settingsApi.openAppConfigFolder()}
              >
                <FolderOpen aria-hidden="true" className="h-3.5 w-3.5" />
                打开配置与日志目录
              </Button>
              <Button
                type="button"
                variant="ghost"
                size="sm"
                onClick={() => setOpen(false)}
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
