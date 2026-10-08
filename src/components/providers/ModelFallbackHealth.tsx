import { RotateCcw } from "lucide-react";
import { useTranslation } from "react-i18next";
import { Button } from "@/components/ui/button";
import { cn } from "@/lib/utils";
import {
  useModelRouteHealth,
  useResetModelRouteHealth,
} from "@/lib/query/failover";

interface RowProps {
  providerId: string;
  appType: string;
  modelId: string;
}

export function ModelFallbackHealthRow({
  providerId,
  appType,
  modelId,
}: RowProps) {
  const { t } = useTranslation();
  const { data: health, isLoading } = useModelRouteHealth(
    providerId,
    appType,
    modelId,
  );
  const reset = useResetModelRouteHealth();
  const state =
    !health || health.consecutiveFailures === 0
      ? "healthy"
      : health.isHealthy
        ? "degraded"
        : "open";
  const labels = {
    healthy: t("modelFallbackHealth.healthy", "Healthy"),
    degraded: t("modelFallbackHealth.degraded", "Degraded"),
    open: t("modelFallbackHealth.open", "Circuit Open"),
  };

  return (
    <div className="rounded-md border border-border/70 p-2 text-xs">
      <div className="flex items-center gap-2">
        <span className="min-w-0 flex-1 truncate font-mono" title={modelId}>
          {modelId}
        </span>
        <span
          className={cn(
            "rounded-full px-2 py-0.5 font-medium",
            state === "healthy" && "bg-emerald-500/10 text-emerald-600",
            state === "degraded" && "bg-amber-500/10 text-amber-600",
            state === "open" && "bg-red-500/10 text-red-600",
          )}
        >
          {isLoading ? t("common.loading", "Loading...") : labels[state]}
        </span>
        <Button
          type="button"
          variant="ghost"
          size="icon"
          className="h-6 w-6"
          aria-label={t("modelFallbackHealth.reset", "Reset model health")}
          disabled={reset.isPending}
          onClick={() => reset.mutate({ providerId, appType, modelId })}
        >
          <RotateCcw className="h-3.5 w-3.5" />
        </Button>
      </div>
      {health && (
        <div className="mt-1 space-y-0.5 text-muted-foreground">
          <div>
            {t("modelFallbackHealth.failures", "Consecutive failures")}:{" "}
            {health.consecutiveFailures}
          </div>
          {health.lastError && (
            <div className="break-words text-red-600/90">
              {health.lastError}
            </div>
          )}
          {health.lastFailureAt && (
            <div>
              {t("modelFallbackHealth.lastFailure", "Last failure")}:{" "}
              {new Date(health.lastFailureAt).toLocaleString()}
            </div>
          )}
          {health.lastSuccessAt && (
            <div>
              {t("modelFallbackHealth.lastSuccess", "Last success")}:{" "}
              {new Date(health.lastSuccessAt).toLocaleString()}
            </div>
          )}
        </div>
      )}
    </div>
  );
}

interface HealthProps {
  providerId: string;
  appType: string;
  models: string[];
  /**
   * 该供应商的出站模型，当它们一个都没命中阶梯首选模型时传入。
   * 非空即代表这个供应商根本不会降级。
   */
  mismatchModels?: string[];
}

export function ModelFallbackHealth({
  providerId,
  appType,
  models,
  mismatchModels = [],
}: HealthProps) {
  const { t } = useTranslation();
  return (
    <section className="mt-4 border-t border-border pt-3">
      <h4 className="mb-2 text-xs font-semibold uppercase tracking-wide text-muted-foreground">
        {t("modelFallbackHealth.title", "Model Fallback")}
      </h4>
      {mismatchModels.length > 0 && (
        <p role="alert" className="mb-2 text-xs text-amber-600">
          {t("modelFallbackHealth.ladderMismatch", {
            models: mismatchModels.join(", "),
          })}
        </p>
      )}
      <div className="grid gap-2 sm:grid-cols-2">
        {models.map((modelId) => (
          <ModelFallbackHealthRow
            key={modelId}
            providerId={providerId}
            appType={appType}
            modelId={modelId}
          />
        ))}
      </div>
    </section>
  );
}
