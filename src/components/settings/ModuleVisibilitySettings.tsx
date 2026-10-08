import { useTranslation } from "react-i18next";
import { FolderOpen } from "lucide-react";
import { ToggleRow } from "@/components/ui/toggle-row";
import type { SettingsFormState } from "@/hooks/useSettings";
import type { VisibleModules } from "@/types";
import {
  DEFAULT_VISIBLE_MODULES,
  MODULE_IDS,
  type ModuleId,
} from "@/config/appConfig";

interface ModuleVisibilitySettingsProps {
  settings: SettingsFormState;
  onChange: (updates: Partial<SettingsFormState>) => void;
}

const MODULE_CONFIG: Record<
  ModuleId,
  { icon: React.ReactNode; titleKey: string; descriptionKey: string }
> = {
  workspace: {
    icon: <FolderOpen className="h-4 w-4 text-emerald-500" />,
    titleKey: "settings.moduleVisibility.workspace",
    descriptionKey: "settings.moduleVisibility.workspaceDescription",
  },
};

export function ModuleVisibilitySettings({
  settings,
  onChange,
}: ModuleVisibilitySettingsProps) {
  const { t } = useTranslation();

  const visibleModules: VisibleModules = {
    ...DEFAULT_VISIBLE_MODULES,
    ...settings.visibleModules,
  };

  const handleToggle = (moduleId: ModuleId, value: boolean) => {
    onChange({
      visibleModules: {
        ...visibleModules,
        [moduleId]: value,
      },
    });
  };

  return (
    <section className="space-y-2">
      <header className="space-y-1">
        <h3 className="text-sm font-medium">
          {t("settings.moduleVisibility.title")}
        </h3>
        <p className="text-xs text-muted-foreground">
          {t("settings.moduleVisibility.description")}
        </p>
      </header>
      <div className="space-y-2">
        {MODULE_IDS.map((moduleId) => {
          const config = MODULE_CONFIG[moduleId];
          return (
            <ToggleRow
              key={moduleId}
              icon={config.icon}
              title={t(config.titleKey)}
              description={t(config.descriptionKey)}
              checked={visibleModules[moduleId]}
              onCheckedChange={(value) => handleToggle(moduleId, value)}
            />
          );
        })}
      </div>
    </section>
  );
}
