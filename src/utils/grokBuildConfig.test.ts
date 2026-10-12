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
