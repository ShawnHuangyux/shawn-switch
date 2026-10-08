import type { AppId } from "@/lib/api/types";
import type { ModelFallbackPolicy } from "@/types";
import {
  extractGrokUpstreamModel,
  parseGrokBuildConfig,
} from "@/utils/grokBuildConfig";
import { extractCodexModelName } from "@/utils/providerConfigUtils";

const CLAUDE_MODEL_ENV_KEYS = [
  "ANTHROPIC_DEFAULT_HAIKU_MODEL",
  "ANTHROPIC_DEFAULT_SONNET_MODEL",
  "ANTHROPIC_DEFAULT_OPUS_MODEL",
  "ANTHROPIC_DEFAULT_FABLE_MODEL",
  "ANTHROPIC_MODEL",
] as const;

function readEnv(
  settingsConfig: Record<string, unknown> | undefined,
  key: string,
): unknown {
  const env = settingsConfig?.env;
  return env && typeof env === "object"
    ? (env as Record<string, unknown>)[key]
    : undefined;
}

/** 部分 Codex 供应商把出站模型直接写在 settingsConfig 顶层，而不是 config TOML 里。 */
function readTopLevelModel(
  settingsConfig: Record<string, unknown> | undefined,
): string | undefined {
  const model = settingsConfig?.model;
  return typeof model === "string" && model.trim() ? model : undefined;
}

/** codex / grokbuild 把 config.toml 原文存在 `settingsConfig.config` 里。 */
function readConfigToml(
  settingsConfig: Record<string, unknown> | undefined,
): string {
  return typeof settingsConfig?.config === "string"
    ? settingsConfig.config
    : "";
}

/**
 * 供应商解析后的**出站模型** —— 也就是模型降级阶梯 `primaryModel` 的匹配键。
 *
 * 必须与后端保持一致：阶梯在 `ModelFallbackPolicy::chain_for` 里按出站模型名
 * 精确匹配，对不上就完全不降级。因此这里解析的口径要跟着后端的
 * `codex_provider_upstream_model` 走，不能各写一套。
 */
export function resolveProviderOutboundModels(
  appId: AppId,
  settingsConfig: Record<string, unknown> | undefined,
): string[] {
  let values: unknown[];
  switch (appId) {
    case "claude":
      values = CLAUDE_MODEL_ENV_KEYS.map((key) => readEnv(settingsConfig, key));
      break;
    case "gemini":
      values = [readEnv(settingsConfig, "GEMINI_MODEL")];
      break;
    case "codex": {
      // 三级回退必须与后端 `codex_provider_upstream_model` 完全一致：
      // 顶层 JSON `model` → Grok 形状 TOML → 普通 Codex TOML。少任何一级，
      // 这些形状的供应商都会解析出空——界面上就是「默认模型空了」，而代理侧
      // 其实一直解析得好好的，于是变成一个只在 UI 上存在的幽灵故障。
      const config = readConfigToml(settingsConfig);
      values = [
        readTopLevelModel(settingsConfig) ??
          extractGrokUpstreamModel(config) ??
          extractCodexModelName(config),
      ];
      break;
    }
    case "grokbuild": {
      // Grok 存的是 Grok 原生 TOML（[models].default + [model."x"]）。
      // 空 config = 官方 xAI OAuth，没有自定义出站模型；此时不能用
      // parseGrokBuildConfig 的默认值兜底，否则会凭空报出一个 grok-4.5。
      const config = readConfigToml(settingsConfig);
      values = config.trim()
        ? [parseGrokBuildConfig(config).upstreamModel]
        : [];
      break;
    }
    default:
      values = [];
  }
  return [
    ...new Set(
      values
        .filter((value): value is string => typeof value === "string")
        .map((value) => value.trim())
        .filter(Boolean),
    ),
  ];
}

/**
 * 该供应商的出站模型是否**一个都没命中**阶梯的首选模型。
 *
 * 命中不了 = 这个供应商根本不会发生模型降级。而界面上阶梯里那些模型没有
 * 失败记录时一律显示健康，所以静默失效时看到的是一屏绿灯——必须显式告警。
 */
export function providerMissesLadder(
  outboundModels: string[],
  ladder: ModelFallbackPolicy | undefined,
): boolean {
  if (!ladder?.enabled || outboundModels.length === 0) return false;
  const primaries = new Set(
    (ladder.chains ?? [])
      .map((chain) => chain.primaryModel.trim())
      .filter(Boolean),
  );
  if (primaries.size === 0) return false;
  return !outboundModels.some((model) => primaries.has(model));
}
