import { useTranslation } from "react-i18next";
import { Alert, AlertDescription } from "@/components/ui/alert";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { Switch } from "@/components/ui/switch";
import type { ModelFallbackPolicy } from "@/types";
import { buildModelFallbackPreview } from "./modelFallbackHelpers";

export type ModelFallbackValidationError =
  | "tooManyChains" | "primaryRequired" | "duplicatePrimary"
  | "tooManyCandidates" | "fallbackRequired" | "duplicateCandidate"
  | "requiresFallback";

export function validateModelFallbackPolicy(policy: ModelFallbackPolicy): ModelFallbackValidationError | null {
  const chains = policy.chains ?? [];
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
  return policy.enabled && !hasFallback ? "requiresFallback" : null;
}

interface Props {
  value: ModelFallbackPolicy | undefined;
  onChange: (value: ModelFallbackPolicy | undefined) => void;
  candidates: string[];
  clientModel?: string;
  localRoutingEnabled?: boolean;
  disabled?: boolean;
}

export function ModelFallbackEditor({ value, onChange, candidates, clientModel = "", localRoutingEnabled = false, disabled = false }: Props) {
  const { t } = useTranslation();
  const policy: ModelFallbackPolicy = value ?? { enabled: false, chains: [] };
  const chains = policy.chains ?? [];
  const updateChains = (next: typeof chains) => onChange({ ...policy, chains: next });
  const validationError = validateModelFallbackPolicy(policy);

  return <section className="space-y-4 rounded-lg border border-white/10 bg-muted/30 p-4">
    <div className="flex items-center justify-between gap-3">
      <div><h4 className="text-sm font-semibold">{t("providerForm.modelFallback.title")}</h4><p className="text-xs text-muted-foreground">{t("providerForm.modelFallback.description")}</p></div>
      <Switch aria-label={t("providerForm.modelFallback.enable")} checked={policy.enabled} disabled={disabled} onCheckedChange={(enabled) => onChange({ ...policy, enabled })} />
    </div>
    {!localRoutingEnabled && <Alert><AlertDescription>{t("providerForm.modelFallback.takeoverWarning")}</AlertDescription></Alert>}
    {policy.enabled && <Alert><AlertDescription>{t("providerForm.modelFallback.billingWarning")} {t("providerForm.modelFallback.streamingWarning")}</AlertDescription></Alert>}
    <datalist id="model-fallback-candidates">{candidates.map((model) => <option key={model} value={model} />)}</datalist>
    {chains.map((chain, chainIndex) => {
      const fallbacks = chain.fallbackModels ?? [];
      const preview = buildModelFallbackPreview(clientModel, chain.primaryModel, fallbacks);
      const unknown = Boolean(chain.primaryModel.trim()) && !candidates.includes(chain.primaryModel.trim());
      return <div key={chainIndex} className="space-y-3 rounded-md border p-3">
        <div className="flex gap-2"><div className="flex-1 space-y-1"><Label htmlFor={`fallback-primary-${chainIndex}`}>{t("providerForm.modelFallback.primaryModel")}</Label><Input id={`fallback-primary-${chainIndex}`} list="model-fallback-candidates" value={chain.primaryModel} disabled={disabled} onChange={(event) => updateChains(chains.map((item, i) => i === chainIndex ? { ...item, primaryModel: event.target.value } : item))} /></div><Button type="button" variant="outline" disabled={disabled} aria-label={t("providerForm.modelFallback.removeChain")} onClick={() => updateChains(chains.filter((_, i) => i !== chainIndex))}>−</Button></div>
        {unknown && <p className="text-xs text-amber-600">{t("providerForm.modelFallback.unknownPrimary")}</p>}
        {fallbacks.map((fallback, fallbackIndex) => <div key={fallbackIndex} className="flex gap-2"><Input aria-label={t("providerForm.modelFallback.fallbackModel")} list="model-fallback-candidates" value={fallback} disabled={disabled} onChange={(event) => updateChains(chains.map((item, i) => i === chainIndex ? { ...item, fallbackModels: fallbacks.map((model, j) => j === fallbackIndex ? event.target.value : model) } : item))} /><Button type="button" variant="outline" disabled={disabled || fallbackIndex === 0} aria-label={t("providerForm.modelFallback.moveFallbackUp")} onClick={() => { const next = [...fallbacks]; [next[fallbackIndex - 1], next[fallbackIndex]] = [next[fallbackIndex], next[fallbackIndex - 1]]; updateChains(chains.map((item, i) => i === chainIndex ? { ...item, fallbackModels: next } : item)); }}>↑</Button><Button type="button" variant="outline" disabled={disabled || fallbackIndex === fallbacks.length - 1} aria-label={t("providerForm.modelFallback.moveFallbackDown")} onClick={() => { const next = [...fallbacks]; [next[fallbackIndex], next[fallbackIndex + 1]] = [next[fallbackIndex + 1], next[fallbackIndex]]; updateChains(chains.map((item, i) => i === chainIndex ? { ...item, fallbackModels: next } : item)); }}>↓</Button><Button type="button" variant="outline" disabled={disabled} aria-label={t("providerForm.modelFallback.removeFallback")} onClick={() => updateChains(chains.map((item, i) => i === chainIndex ? { ...item, fallbackModels: fallbacks.filter((_, j) => j !== fallbackIndex) } : item))}>−</Button></div>)}
        <Button type="button" variant="outline" disabled={disabled || fallbacks.length >= 4} onClick={() => updateChains(chains.map((item, i) => i === chainIndex ? { ...item, fallbackModels: [...fallbacks, ""] } : item))}>{t("providerForm.modelFallback.addFallback")}</Button>
        <p className="text-xs text-muted-foreground">{t("providerForm.modelFallback.preview")}: {preview.map((step) => `${t(`providerForm.modelFallback.previewLabels.${step.label}`)}: ${step.model}`).join(" → ")}</p>
      </div>;
    })}
    <Button type="button" variant="outline" disabled={disabled || chains.length >= 10} aria-label={t("providerForm.modelFallback.addChain")} onClick={() => updateChains([...chains, { primaryModel: candidates[0] ?? "", fallbackModels: [] }])}>{t("providerForm.modelFallback.addChain")}</Button>
    {validationError && <p role="alert" className="text-xs text-destructive">{t(`providerForm.modelFallback.validation.${validationError}`)}</p>}
  </section>;
}
