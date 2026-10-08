import { describe, expect, it } from "vitest";
import {
  providerMissesLadder,
  resolveProviderOutboundModels,
} from "@/components/providers/forms/modelFallbackHelpers";

/**
 * 这些用例锁的是**前后端解析口径一致**，不是某个函数的内部行为。
 *
 * 对照物是 `src-tauri/src/proxy/providers/codex.rs` 的
 * `codex_provider_upstream_model`：顶层 JSON `model` → Grok 形状 TOML →
 * 普通 Codex TOML。前端少任何一级，对应形状的供应商都会在界面上显示成
 * 「默认模型为空」，而代理侧照常降级——一个只在 UI 上存在的幽灵故障。
 */
describe("resolveProviderOutboundModels — codex 三级回退", () => {
  it("读顶层 JSON model（后端第一优先级）", () => {
    expect(
      resolveProviderOutboundModels("codex", {
        model: " gpt-5.6-sol ",
        config: 'model = "should-not-win"\n',
      }),
    ).toEqual(["gpt-5.6-sol"]);
  });

  it("顶层 JSON model 为空串时不算命中，继续往下退", () => {
    expect(
      resolveProviderOutboundModels("codex", {
        model: "   ",
        config: 'model = "from-toml"\n',
      }),
    ).toEqual(["from-toml"]);
  });

  it("读 Grok 形状 TOML（后端第二优先级）", () => {
    const config = [
      "[models]",
      'default = "fast"',
      "",
      '[model."fast"]',
      'model = "grok-4.5-fast"',
      'base_url = "https://api.x.ai/v1"',
      'name = "xAI"',
      'api_backend = "responses"',
      "context_window = 500000",
      "",
    ].join("\n");

    expect(resolveProviderOutboundModels("codex", { config })).toEqual([
      "grok-4.5-fast",
    ]);
  });

  it("读普通 Codex TOML（后端第三优先级）", () => {
    const config = [
      'model_provider = "custom"',
      'model = "glm-5.4"',
      "",
      "[model_providers.custom]",
      'name = "zhipu"',
      "",
    ].join("\n");

    expect(resolveProviderOutboundModels("codex", { config })).toEqual([
      "glm-5.4",
    ]);
  });

  it("model 只存在于子表时解析为空——与后端 TOML 根表语义一致", () => {
    const config = [
      'model_provider = "custom"',
      "",
      "[profiles.default]",
      'model = "profile-only"',
      "",
    ].join("\n");

    expect(resolveProviderOutboundModels("codex", { config })).toEqual([]);
  });

  it("`[[array]]` 表头之后的 model 不再被误读成顶层", () => {
    const config = [
      'model_provider = "custom"',
      "",
      "[[profiles]]",
      'model = "inside-array-table"',
      "",
    ].join("\n");

    expect(resolveProviderOutboundModels("codex", { config })).toEqual([]);
  });

  it("空配置解析为空而不是兜底出一个模型", () => {
    expect(resolveProviderOutboundModels("codex", {})).toEqual([]);
    expect(resolveProviderOutboundModels("codex", undefined)).toEqual([]);
  });
});

describe("resolveProviderOutboundModels — 其他 app", () => {
  it("claude 收集五个模型 env 并去重", () => {
    expect(
      resolveProviderOutboundModels("claude", {
        env: {
          ANTHROPIC_MODEL: "claude-opus-5",
          ANTHROPIC_DEFAULT_OPUS_MODEL: "claude-opus-5",
          ANTHROPIC_DEFAULT_HAIKU_MODEL: " claude-haiku-4-5 ",
        },
      }),
    ).toEqual(["claude-haiku-4-5", "claude-opus-5"]);
  });

  it("grokbuild 空配置不兜底出 grok-4.5（官方 OAuth 没有自定义出站模型）", () => {
    expect(
      resolveProviderOutboundModels("grokbuild", { config: "  " }),
    ).toEqual([]);
  });
});

describe("providerMissesLadder", () => {
  const ladder = {
    enabled: true,
    chains: [{ primaryModel: "glm-5.4", fallbackModels: ["gpt-5.6-sol"] }],
  };

  it("出站模型命中首选模型时不告警", () => {
    expect(providerMissesLadder(["glm-5.4"], ladder)).toBe(false);
  });

  it("出站模型一个都没命中时告警", () => {
    expect(providerMissesLadder(["deepseek-v4-flash"], ladder)).toBe(true);
  });

  it("解析不出出站模型时不告警——那是未知，不是不命中", () => {
    expect(providerMissesLadder([], ladder)).toBe(false);
  });

  it("阶梯关闭时不告警", () => {
    expect(providerMissesLadder(["x"], { ...ladder, enabled: false })).toBe(
      false,
    );
  });
});
