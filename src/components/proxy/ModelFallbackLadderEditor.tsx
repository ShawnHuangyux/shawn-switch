import { useTranslation } from "react-i18next";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import type { ModelFallbackPolicy } from "@/types";

export type ModelFallbackValidationError =
  | "tooManyChains"
  | "primaryRequired"
  | "duplicatePrimary"
  | "tooManyCandidates"
  | "fallbackRequired"
  | "duplicateCandidate"
  | "requiresFallback";

export function validateModelFallbackLadder(
  ladder: ModelFallbackPolicy,
): ModelFallbackValidationError | null {
  const chains = ladder.chains ?? [];
  if (chains.length > 10) return "tooManyChains";
  const primaries = new Set<string>();
  let hasFallback = false;
  for (const chain of chains) {
    const primary = chain.primaryModel.trim();
    if (!primary) return "primaryRequired";
    if (primaries.has(primary)) return "duplicatePrimary";
    primaries.add(primary);
    const fallbacks = chain.fallbackModels ?? [];
    if (fallbacks.length + 1 > 5) return "tooManyCandidates";
    const candidates = new Set([primary]);
    for (const rawFallback of fallbacks) {
      const fallback = rawFallback.trim();
      if (!fallback) return "fallbackRequired";
      if (candidates.has(fallback)) return "duplicateCandidate";
      candidates.add(fallback);
    }
    hasFallback ||= fallbacks.length > 0;
  }
  return ladder.enabled && !hasFallback ? "requiresFallback" : null;
}

/** 参与降级、但出站模型没命中任何首选模型的供应商。 */
export interface LadderMismatch {
  name: string;
  outboundModels: string[];
}

interface Props {
  value: ModelFallbackPolicy | undefined;
  onChange: (value: ModelFallbackPolicy) => void;
  /** 出站模型候选，用于输入补全 */
  candidates?: string[];
  /** 出站模型对不上阶梯的供应商，非阻塞告警 */
  mismatches?: LadderMismatch[];
  disabled?: boolean;
}

/**
 * app 级模型降级阶梯编辑器。
 *
 * 阶梯对所有参与降级的供应商共用；扫描是模型主序的——每一档模型会先在所有
 * 参与的供应商上试一遍，全失败才下探到下一档。
 */
export function ModelFallbackLadderEditor({
  value,
  onChange,
  candidates = [],
  mismatches = [],
  disabled = false,
}: Props) {
  const { t } = useTranslation();
  const ladder: ModelFallbackPolicy = value ?? { enabled: false, chains: [] };
  const chains = ladder.chains ?? [];
  const updateChains = (next: typeof chains) =>
    onChange({ ...ladder, chains: next });
  const validationError = validateModelFallbackLadder(ladder);

  return (
    <section className="space-y-4 rounded-lg border border-white/10 bg-muted/30 p-4">
      <div className="flex items-center justify-between gap-3">
        <div>
          <h4 className="text-sm font-semibold">
            {t("proxy.modelFallback.title")}
          </h4>
          <p className="text-xs text-muted-foreground">
            {t("proxy.modelFallback.description")}
          </p>
        </div>
        <Switch
          aria-label={t("proxy.modelFallback.enable")}
          checked={ladder.enabled}
          disabled={disabled}
          onCheckedChange={(enabled) => onChange({ ...ladder, enabled })}
        />
      </div>
      {ladder.enabled && (
        <Alert>
          <AlertDescription>
            {t("proxy.modelFallback.breadthFirstNote")}{" "}
            {t("proxy.modelFallback.billingWarning")}{" "}
            {t("proxy.modelFallback.streamingWarning")}
          </AlertDescription>
        </Alert>
      )}
      {ladder.enabled && mismatches.length > 0 && (
        <Alert className="border-amber-500/50 text-amber-600 dark:border-amber-500">
          <AlertDescription>
            <p>{t("proxy.modelFallback.mismatchWarning")}</p>
            <ul className="mt-1 list-disc pl-4">
              {mismatches.map((mismatch) => (
                <li key={mismatch.name}>
                  {t("proxy.modelFallback.mismatchEntry", {
                    provider: mismatch.name,
                    models: mismatch.outboundModels.join(", "),
                  })}
                </li>
              ))}
            </ul>
          </AlertDescription>
        </Alert>
      )}
      <datalist id="model-fallback-candidates">
        {candidates.map((model) => (
          <option key={model} value={model} />
        ))}
      </datalist>
      {chains.map((chain, chainIndex) => {
        const fallbacks = chain.fallbackModels ?? [];
        return (
          <div key={chainIndex} className="space-y-3 rounded-md border p-3">
            <div className="flex gap-2">
              <div className="flex-1 space-y-1">
                <Label htmlFor={`fallback-primary-${chainIndex}`}>
                  {t("proxy.modelFallback.primaryModel")}
                </Label>
                <Input
                  id={`fallback-primary-${chainIndex}`}
                  list="model-fallback-candidates"
                  value={chain.primaryModel}
                  disabled={disabled}
                  onChange={(event) =>
                    updateChains(
                      chains.map((item, i) =>
                        i === chainIndex
                          ? { ...item, primaryModel: event.target.value }
                          : item,
                      ),
                    )
                  }
                />
              </div>
              <Button
                type="button"
                variant="outline"
                disabled={disabled}
                aria-label={t("proxy.modelFallback.removeChain")}
                onClick={() =>
                  updateChains(chains.filter((_, i) => i !== chainIndex))
                }
              >
                −
              </Button>
            </div>
            {fallbacks.map((fallback, fallbackIndex) => (
              <div key={fallbackIndex} className="flex gap-2">
                <Input
                  aria-label={t("proxy.modelFallback.fallbackModel")}
                  list="model-fallback-candidates"
                  value={fallback}
                  disabled={disabled}
                  onChange={(event) =>
                    updateChains(
                      chains.map((item, i) =>
                        i === chainIndex
                          ? {
                              ...item,
                              fallbackModels: fallbacks.map((model, j) =>
                                j === fallbackIndex
                                  ? event.target.value
                                  : model,
                              ),
                            }
                          : item,
                      ),
                    )
                  }
                />
                <Button
                  type="button"
                  variant="outline"
                  disabled={disabled || fallbackIndex === 0}
                  aria-label={t("proxy.modelFallback.moveFallbackUp")}
                  onClick={() => {
                    const next = [...fallbacks];
                    [next[fallbackIndex - 1], next[fallbackIndex]] = [
                      next[fallbackIndex],
                      next[fallbackIndex - 1],
                    ];
                    updateChains(
                      chains.map((item, i) =>
                        i === chainIndex
                          ? { ...item, fallbackModels: next }
                          : item,
                      ),
                    );
                  }}
                >
                  ↑
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  disabled={disabled || fallbackIndex === fallbacks.length - 1}
                  aria-label={t("proxy.modelFallback.moveFallbackDown")}
                  onClick={() => {
                    const next = [...fallbacks];
                    [next[fallbackIndex], next[fallbackIndex + 1]] = [
                      next[fallbackIndex + 1],
                      next[fallbackIndex],
                    ];
                    updateChains(
                      chains.map((item, i) =>
                        i === chainIndex
                          ? { ...item, fallbackModels: next }
                          : item,
                      ),
                    );
                  }}
                >
                  ↓
                </Button>
                <Button
                  type="button"
                  variant="outline"
                  disabled={disabled}
                  aria-label={t("proxy.modelFallback.removeFallback")}
                  onClick={() =>
                    updateChains(
                      chains.map((item, i) =>
                        i === chainIndex
                          ? {
                              ...item,
                              fallbackModels: fallbacks.filter(
                                (_, j) => j !== fallbackIndex,
                              ),
                            }
                          : item,
                      ),
                    )
                  }
                >
                  −
                </Button>
              </div>
            ))}
            <Button
              type="button"
              variant="outline"
              disabled={disabled || fallbacks.length >= 4}
              onClick={() =>
                updateChains(
                  chains.map((item, i) =>
                    i === chainIndex
                      ? { ...item, fallbackModels: [...fallbacks, ""] }
                      : item,
                  ),
                )
              }
            >
              {t("proxy.modelFallback.addFallback")}
            </Button>
            {/* 预览体现「模型 × 供应商」两维：每一档都会横扫所有参与的供应商。 */}
            <ol className="space-y-1 text-xs text-muted-foreground">
              {[chain.primaryModel, ...fallbacks]
                .map((model) => model.trim())
                .filter(Boolean)
                .map((model, tier) => (
                  <li key={`${tier}-${model}`}>
                    {t("proxy.modelFallback.tierPreview", {
                      tier,
                      model,
                    })}
                  </li>
                ))}
            </ol>
          </div>
        );
      })}
      <Button
        type="button"
        variant="outline"
        disabled={disabled || chains.length >= 10}
        aria-label={t("proxy.modelFallback.addChain")}
        onClick={() =>
          updateChains([
            ...chains,
            { primaryModel: candidates[0] ?? "", fallbackModels: [] },
          ])
        }
      >
        {t("proxy.modelFallback.addChain")}
      </Button>
      {validationError && (
        <p role="alert" className="text-xs text-destructive">
          {t(`proxy.modelFallback.validation.${validationError}`)}
        </p>
      )}
    </section>
  );
}
