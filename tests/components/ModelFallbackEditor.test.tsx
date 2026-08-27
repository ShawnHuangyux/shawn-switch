import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ModelFallbackEditor, validateModelFallbackPolicy } from "@/components/providers/forms/ModelFallbackEditor";
import { buildModelFallbackCandidates, buildModelFallbackPreview } from "@/components/providers/forms/modelFallbackHelpers";

describe("model fallback helpers", () => {
  it("extracts final outbound Claude mappings and previews the route", () => {
    const candidates = buildModelFallbackCandidates("claude", {
      env: {
        ANTHROPIC_DEFAULT_HAIKU_MODEL: " mapped-haiku ",
        ANTHROPIC_DEFAULT_SONNET_MODEL: "mapped-sonnet",
        ANTHROPIC_MODEL: "mapped-default",
      },
    });
    expect(candidates).toEqual(["mapped-haiku", "mapped-sonnet", "mapped-default"]);
    expect(buildModelFallbackPreview("client-alias", "mapped-sonnet", ["backup"])).toEqual([
      { label: "client", model: "client-alias" },
      { label: "primary", model: "mapped-sonnet" },
      { label: "fallback", model: "backup" },
    ]);
  });

  it("matches Rust validation boundaries and case-sensitive duplicate rules", () => {
    expect(validateModelFallbackPolicy({ enabled: true, chains: [] })).toBe("requiresFallback");
    expect(validateModelFallbackPolicy({ enabled: false, chains: [{ primaryModel: " ", fallbackModels: [] }] })).toBe("primaryRequired");
    expect(validateModelFallbackPolicy({ enabled: false, chains: [{ primaryModel: "a", fallbackModels: ["a"] }] })).toBe("duplicateCandidate");
    expect(validateModelFallbackPolicy({ enabled: false, chains: [{ primaryModel: "a", fallbackModels: ["A"] }] })).toBeNull();
    expect(validateModelFallbackPolicy({ enabled: false, chains: [{ primaryModel: "a", fallbackModels: ["b", "c", "d", "e", "f"] }] })).toBe("tooManyCandidates");
    expect(validateModelFallbackPolicy({ enabled: false, chains: Array.from({ length: 11 }, (_, i) => ({ primaryModel: String(i), fallbackModels: [] })) })).toBe("tooManyChains");
  });
});

describe("ModelFallbackEditor", () => {
  it("adds, edits, reorders, and removes controlled chains", () => {
    const onChange = vi.fn();
    const { rerender } = render(<ModelFallbackEditor value={undefined} onChange={onChange} candidates={["a", "b"]} clientModel="alias" localRoutingEnabled />);
    fireEvent.click(screen.getByRole("button", { name: "providerForm.modelFallback.addChain" }));
    const policy = onChange.mock.lastCall![0];
    expect(policy.chains).toHaveLength(1);
    rerender(<ModelFallbackEditor value={{ enabled: false, chains: [{ primaryModel: "a", fallbackModels: ["b", "c"] }] }} onChange={onChange} candidates={["a", "b", "c"]} clientModel="alias" localRoutingEnabled />);
    fireEvent.click(screen.getAllByRole("button", { name: "providerForm.modelFallback.moveFallbackDown" })[0]);
    expect(onChange.mock.lastCall![0].chains[0].fallbackModels).toEqual(["c", "b"]);
    fireEvent.click(screen.getAllByRole("button", { name: "providerForm.modelFallback.removeFallback" })[0]);
    expect(onChange.mock.lastCall![0].chains[0].fallbackModels).toEqual(["c"]);
    fireEvent.click(screen.getByRole("button", { name: "providerForm.modelFallback.removeChain" }));
    expect(onChange.mock.lastCall![0].chains).toEqual([]);
  });
});
