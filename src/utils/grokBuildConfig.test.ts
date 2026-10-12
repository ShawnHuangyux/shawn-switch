import { describe, expect, it } from "vitest";
import { extractGrokUpstreamModel } from "./grokBuildConfig";

describe("Codex compatibility with Grok TOML", () => {
  it("reads the selected profile's upstream model", () => {
    expect(
      extractGrokUpstreamModel(
        '[models]\ndefault = "selected"\n[model.selected]\nmodel = " x-ai/grok-4.5 "\n[model.other]\nmodel = "unused"\n',
      ),
    ).toBe("x-ai/grok-4.5");
  });

  it("reads the selected model after a large comment-heavy document", () => {
    const comments = "# provider compatibility comment\n".repeat(20_000);
    const keys = Array.from(
      { length: 20_000 },
      (_, index) => `setting${index} = ${index}\n`,
    ).join("");

    expect(
      extractGrokUpstreamModel(
        `${comments}${keys}[models]\ndefault = "selected"\n[model.selected]\nmodel = "x-ai/grok-4.5"\n`,
      ),
    ).toBe("x-ai/grok-4.5");
  });

  it.each([
    "# compatibility comment\n".repeat(20_000) + "invalid = [",
    "array = [" + "# unterminated array comment\n".repeat(20_000),
    'value = "unterminated' + "\\".repeat(20_000),
  ])(
    "rejects large malformed documents without inventing a model",
    (config) => {
      expect(extractGrokUpstreamModel(config)).toBeUndefined();
    },
  );

  it.each([
    undefined,
    "",
    "not = [valid",
    'model = "gpt-5"',
    '[models]\ndefault = "missing"\n',
    '[models]\ndefault = "selected"\n[model.selected]\nmodel = " "\n',
    '[models]\ndefault = "selected"\n[model.selected]\nmodel = 42\n',
  ])("does not invent a model for %s", (config) => {
    expect(extractGrokUpstreamModel(config)).toBeUndefined();
  });
});
