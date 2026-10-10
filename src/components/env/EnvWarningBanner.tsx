import { useState } from "react";
import { useTranslation } from "react-i18next";
import { AlertTriangle, ChevronDown, ChevronUp, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { EnvConflict } from "@/types/env";

interface EnvWarningBannerProps {
  conflicts: EnvConflict[];
  onDismiss: () => void;
}

export function EnvWarningBanner({
  conflicts,
  onDismiss,
}: EnvWarningBannerProps) {
  const { t } = useTranslation();
  const [expanded, setExpanded] = useState(false);
  if (!conflicts.length) return null;
  const unique = [
    ...new Map(
      conflicts.map((c) => [`${c.varName}:${c.sourcePath}`, c]),
    ).values(),
  ];
  const getSourceDescription = (conflict: EnvConflict): string => {
    if (conflict.sourceType === "system") {
      if (conflict.sourcePath.includes("HKEY_CURRENT_USER")) {
        return t("env.source.userRegistry");
      }
      if (conflict.sourcePath.includes("HKEY_LOCAL_MACHINE")) {
        return t("env.source.systemRegistry");
      }
      return t("env.source.systemEnv");
    }
    return conflict.sourcePath;
  };
  return (
    <div
      role="alert"
      className="fixed top-0 left-0 right-0 z-[100] bg-yellow-50 dark:bg-yellow-950 border-b border-yellow-200 dark:border-yellow-900 shadow-lg"
    >
      <div className="container mx-auto px-4 py-3 flex items-start gap-3">
        <AlertTriangle className="h-5 w-5 text-yellow-600 mt-0.5" />
        <div className="flex-1 min-w-0">
          <div className="flex items-center justify-between gap-3">
            <div>
              <h3 className="text-sm font-semibold">
                {t("env.warning.title")}
              </h3>
              <p className="text-sm">
                {t("env.warning.description", { count: unique.length })}
              </p>
            </div>
            <div className="flex items-center gap-2">
              <Button
                variant="ghost"
                size="sm"
                onClick={() => setExpanded(!expanded)}
              >
                {t(expanded ? "env.actions.collapse" : "env.actions.expand")}
                {expanded ? (
                  <ChevronUp className="h-4 w-4 ml-1" />
                ) : (
                  <ChevronDown className="h-4 w-4 ml-1" />
                )}
              </Button>
              <Button
                variant="ghost"
                size="icon"
                aria-label={t("common.close")}
                onClick={onDismiss}
              >
                <X className="h-4 w-4" />
              </Button>
            </div>
          </div>
          {expanded && (
            <div className="mt-4 max-h-96 overflow-y-auto space-y-2">
              {unique.map((c) => (
                <div
                  key={`${c.varName}:${c.sourcePath}`}
                  className="p-3 bg-white dark:bg-gray-900 rounded-md border border-yellow-200 dark:border-yellow-900"
                >
                  <strong className="text-sm">{c.varName}</strong>
                  <p className="text-xs break-all">
                    {t("env.field.value")}: {c.varValue}
                  </p>
                  <p className="text-xs break-all">
                    {t("env.field.source")}: {getSourceDescription(c)}
                  </p>
                </div>
              ))}
              <p className="text-sm">{t("env.warning.manualResolution")}</p>
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
