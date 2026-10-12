import { parse as parseToml } from "smol-toml";

const asRecord = (value: unknown): Record<string, unknown> | undefined =>
  value && typeof value === "object" && !Array.isArray(value)
    ? (value as Record<string, unknown>)
    : undefined;

const asString = (value: unknown, fallback = "") =>
  typeof value === "string" ? value : fallback;

/** Codex 兼容 Grok 形状的 TOML；没有声明上游模型时不生成默认值。 */
export function extractGrokUpstreamModel(
  configToml: string | undefined,
): string | undefined {
  if (!configToml?.trim()) return undefined;

  try {
    const root = asRecord(parseToml(configToml));
    const defaultModel = asString(asRecord(root?.models)?.default).trim();
    if (!defaultModel) return undefined;
    const selected = asRecord(asRecord(root?.model)?.[defaultModel]);
    return asString(selected?.model).trim() || undefined;
  } catch {
    return undefined;
  }
}
