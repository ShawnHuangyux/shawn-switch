import type { AppId } from "@/lib/api/types";

const CLAUDE_MODEL_ENV_KEYS = [
  "ANTHROPIC_DEFAULT_HAIKU_MODEL",
  "ANTHROPIC_DEFAULT_SONNET_MODEL",
  "ANTHROPIC_DEFAULT_OPUS_MODEL",
  "ANTHROPIC_DEFAULT_FABLE_MODEL",
  "ANTHROPIC_MODEL",
] as const;

export function buildModelFallbackCandidates(
  appId: AppId,
  settingsConfig: Record<string, unknown> | undefined,
  formModels: string[] = [],
): string[] {
  const values = appId === "claude"
    ? CLAUDE_MODEL_ENV_KEYS.map((key) => {
        const env = settingsConfig?.env;
        return env && typeof env === "object"
          ? (env as Record<string, unknown>)[key]
          : undefined;
      })
    : formModels;
  return [...new Set(values.filter((value): value is string => typeof value === "string").map((value) => value.trim()).filter(Boolean))];
}

export function buildModelFallbackPreview(
  clientModel: string,
  primaryModel: string,
  fallbackModels: string[],
): Array<{ label: "client" | "primary" | "fallback"; model: string }> {
  const steps: Array<{
    label: "client" | "primary" | "fallback";
    model: string;
  }> = [
    { label: "client", model: clientModel.trim() || primaryModel.trim() },
    { label: "primary", model: primaryModel.trim() },
    ...fallbackModels.map((model) => ({ label: "fallback" as const, model: model.trim() })),
  ];
  return steps.filter((step) => step.model);
}
