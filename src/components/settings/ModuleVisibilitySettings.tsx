import { useTranslation } from "react-i18next";
import { Book, FolderOpen, History, Wrench } from "lucide-react";
import { ToggleRow } from "@/components/ui/toggle-row";
import { McpIcon } from "@/components/BrandIcons";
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
  skills: {
    icon: <Wrench className="h-4 w-4 text-amber-500" />,
    titleKey: "settings.moduleVisibility.skills",
    descriptionKey: "settings.moduleVisibility.skillsDescription",
  },
  mcp: {
    icon: <McpIcon size={16} />,
    titleKey: "settings.moduleVisibility.mcp",
    descriptionKey: "settings.moduleVisibility.mcpDescription",
  },
  prompts: {
    icon: <Book className="h-4 w-4 text-sky-500" />,
    titleKey: "settings.moduleVisibility.prompts",
    descriptionKey: "settings.moduleVisibility.promptsDescription",
  },
  sessions: {
    icon: <History className="h-4 w-4 text-violet-500" />,
    titleKey: "settings.moduleVisibility.sessions",
    descriptionKey: "settings.moduleVisibility.sessionsDescription",
  },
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
