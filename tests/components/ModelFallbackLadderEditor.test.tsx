import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import {
  ModelFallbackLadderEditor,
  validateModelFallbackLadder,
} from "@/components/proxy/ModelFallbackLadderEditor";
import {
  providerMissesLadder,
  resolveProviderOutboundModels,
} from "@/components/providers/forms/modelFallbackHelpers";

describe("model fallback helpers", () => {
  it("extracts the final outbound Claude mappings as ladder candidates", () => {
    expect(
      resolveProviderOutboundModels("claude", {
        env: {
          ANTHROPIC_DEFAULT_HAIKU_MODEL: " mapped-haiku ",
          ANTHROPIC_DEFAULT_SONNET_MODEL: "mapped-sonnet",
          ANTHROPIC_MODEL: "mapped-default",
        },
      }),
    ).toEqual(["mapped-haiku", "mapped-sonnet", "mapped-default"]);
  });

  it("reads the Codex outbound model from the stored config.toml", () => {
    expect(
      resolveProviderOutboundModels("codex", {
        config: [
          'model_provider = "custom"',
          'model = "glm-5.4"',
          "",
          "[model_providers.custom]",
          'name = "DeepSeek"',
          'base_url = "https://aihub.example.com"',
        ].join("\n"),
      }),
    ).toEqual(["glm-5.4"]);
  });

  it("returns nothing for missing or unparsable provider config", () => {
    expect(resolveProviderOutboundModels("codex", undefined)).toEqual([]);
    expect(resolveProviderOutboundModels("codex", { config: "" })).toEqual([]);
    expect(
      resolveProviderOutboundModels("codex", { config: "not = [valid" }),
    ).toEqual([]);
    expect(resolveProviderOutboundModels("gemini", { env: {} })).toEqual([]);
  });

  it("reads the Gemini outbound model from env", () => {
    expect(
      resolveProviderOutboundModels("gemini", {
        env: { GEMINI_MODEL: " gemini-3.5-flash " },
      }),
    ).toEqual(["gemini-3.5-flash"]);
  });

  /// 空 config = 官方 xAI OAuth，不能被 parseGrokBuildConfig 的默认值兜出一个假模型。
  it("reads the Grok upstream model but never invents one for official OAuth", () => {
    expect(
      resolveProviderOutboundModels("grokbuild", {
        config: [
          "[models]",
          'default = "grok-profile"',
          "",
          '[model."grok-profile"]',
          'model = "x-ai/grok-4.5"',
          'base_url = "https://example.com/v1"',
        ].join("\n"),
      }),
    ).toEqual(["x-ai/grok-4.5"]);
    expect(resolveProviderOutboundModels("grokbuild", { config: "" })).toEqual(
      [],
    );
  });

  /// 后端 `chain_for` 是精确匹配；对不上就完全不降级，必须能被识别出来。
  it("flags providers whose outbound model matches no primary model", () => {
    const ladder = {
      enabled: true,
      chains: [{ primaryModel: "glm-5.3", fallbackModels: ["gpt-5.6-luna"] }],
    };
    expect(providerMissesLadder(["glm-5.4"], ladder)).toBe(true);
    expect(providerMissesLadder(["glm-5.3"], ladder)).toBe(false);
    // Claude 有多个出站模型，命中任意一个就不算失配。
    expect(providerMissesLadder(["haiku", "glm-5.3"], ladder)).toBe(false);
    // 阶梯关闭、无链、或解析不出出站模型时都不该误报。
    expect(
      providerMissesLadder(["glm-5.4"], { ...ladder, enabled: false }),
    ).toBe(false);
    expect(
      providerMissesLadder(["glm-5.4"], { enabled: true, chains: [] }),
    ).toBe(false);
    expect(providerMissesLadder([], ladder)).toBe(false);
    expect(providerMissesLadder(["glm-5.4"], undefined)).toBe(false);
  });

  it("matches Rust validation boundaries and case-sensitive duplicate rules", () => {
    expect(validateModelFallbackLadder({ enabled: true, chains: [] })).toBe(
      "requiresFallback",
    );
    expect(
      validateModelFallbackLadder({
        enabled: false,
        chains: [{ primaryModel: " ", fallbackModels: [] }],
      }),
    ).toBe("primaryRequired");
    expect(
      validateModelFallbackLadder({
        enabled: false,
        chains: [{ primaryModel: "a", fallbackModels: ["a"] }],
      }),
    ).toBe("duplicateCandidate");
    expect(
      validateModelFallbackLadder({
        enabled: false,
        chains: [{ primaryModel: "a", fallbackModels: ["A"] }],
      }),
    ).toBeNull();
    expect(
      validateModelFallbackLadder({
        enabled: false,
        chains: [
          { primaryModel: "a", fallbackModels: ["b", "c", "d", "e", "f"] },
        ],
      }),
    ).toBe("tooManyCandidates");
    expect(
      validateModelFallbackLadder({
        enabled: false,
        chains: Array.from({ length: 11 }, (_, i) => ({
          primaryModel: String(i),
          fallbackModels: [],
        })),
      }),
    ).toBe("tooManyChains");
  });
});

describe("ModelFallbackLadderEditor", () => {
  it("adds, reorders, and removes controlled ladders", () => {
    const onChange = vi.fn();
    const { rerender } = render(
      <ModelFallbackLadderEditor
        value={undefined}
        onChange={onChange}
        candidates={["a", "b"]}
      />,
    );
    fireEvent.click(
      screen.getByRole("button", { name: "proxy.modelFallback.addChain" }),
    );
    expect(onChange.mock.lastCall![0].chains).toHaveLength(1);

    rerender(
      <ModelFallbackLadderEditor
        value={{
          enabled: false,
          chains: [{ primaryModel: "a", fallbackModels: ["b", "c"] }],
        }}
        onChange={onChange}
        candidates={["a", "b", "c"]}
      />,
    );
    fireEvent.click(
      screen.getAllByRole("button", {
        name: "proxy.modelFallback.moveFallbackDown",
      })[0],
    );
    expect(onChange.mock.lastCall![0].chains[0].fallbackModels).toEqual([
      "c",
      "b",
    ]);
    fireEvent.click(
      screen.getAllByRole("button", {
        name: "proxy.modelFallback.removeFallback",
      })[0],
    );
    expect(onChange.mock.lastCall![0].chains[0].fallbackModels).toEqual(["c"]);
    fireEvent.click(
      screen.getByRole("button", { name: "proxy.modelFallback.removeChain" }),
    );
    expect(onChange.mock.lastCall![0].chains).toEqual([]);
  });

  /// 预览必须体现「模型 × 供应商」两维，而不是单个供应商内的一条链。
  it("previews one rung per model, each swept across every participating provider", () => {
    render(
      <ModelFallbackLadderEditor
        value={{
          enabled: true,
          chains: [
            { primaryModel: "claude-haiku", fallbackModels: ["claude-sonnet"] },
          ],
        }}
        onChange={vi.fn()}
      />,
    );
    const rungs = screen.getAllByRole("listitem");
    expect(rungs).toHaveLength(2);
    expect(rungs[0].textContent).toContain("proxy.modelFallback.tierPreview");
  });

  /// 出站模型对不上首选模型时降级会静默失效，编辑现场必须点名到具体供应商。
  it("names providers whose outbound model misses the ladder", () => {
    const { rerender } = render(
      <ModelFallbackLadderEditor
        value={{
          enabled: true,
          chains: [
            { primaryModel: "glm-5.3", fallbackModels: ["gpt-5.6-sol"] },
          ],
        }}
        onChange={vi.fn()}
        mismatches={[{ name: "AI Hub", outboundModels: ["glm-5.4"] }]}
      />,
    );
    expect(
      screen.getByText("proxy.modelFallback.mismatchWarning"),
    ).toBeTruthy();
    expect(screen.getByText("proxy.modelFallback.mismatchEntry")).toBeTruthy();

    // 阶梯关闭时不告警：此时不降级是预期行为，不是配置错误。
    rerender(
      <ModelFallbackLadderEditor
        value={{
          enabled: false,
          chains: [
            { primaryModel: "glm-5.3", fallbackModels: ["gpt-5.6-sol"] },
          ],
        }}
        onChange={vi.fn()}
        mismatches={[{ name: "AI Hub", outboundModels: ["glm-5.4"] }]}
      />,
    );
    expect(
      screen.queryByText("proxy.modelFallback.mismatchWarning"),
    ).toBeNull();
  });
});
