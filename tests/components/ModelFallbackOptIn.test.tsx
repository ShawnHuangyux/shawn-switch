import { render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { ModelFallbackOptIn } from "@/components/providers/forms/ModelFallbackOptIn";
import type { ModelFallbackPolicy } from "@/types";

let ladder: ModelFallbackPolicy | undefined = {
  enabled: true,
  chains: [
    {
      primaryModel: "glm-5.3",
      fallbackModels: ["gpt-5.6-luna", "gpt-5.6-sol"],
    },
  ],
};

vi.mock("@/lib/query/proxy", () => ({
  useAppProxyConfig: () => ({ data: { modelFallbackLadder: ladder } }),
}));
vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

function renderOptIn(outboundModels: string[], enabled = true) {
  return render(
    <ModelFallbackOptIn
      id="opt-in"
      appId="codex"
      enabled={enabled}
      onChange={vi.fn()}
      outboundModels={outboundModels}
    />,
  );
}

describe("ModelFallbackOptIn", () => {
  /// 开关旁边必须摊开这个供应商真正会走的降级顺序，否则只剩一个"开/关"，
  /// 看不出加入之后到底会怎么降级。
  it("spells out the chain the provider actually follows", () => {
    renderOptIn(["glm-5.3"]);
    expect(
      screen.getByText("glm-5.3 → gpt-5.6-luna → gpt-5.6-sol"),
    ).toBeInTheDocument();
    expect(screen.queryByRole("alert")).toBeNull();
  });

  it("warns when the outbound model matches no chain", () => {
    renderOptIn(["glm-5.4"]);
    expect(screen.getByRole("alert").textContent).toBe(
      "providerForm.modelFallback.noMatchingChain",
    );
  });

  it("says nothing falls back while the app-level ladder is off", () => {
    ladder = { enabled: false, chains: [] };
    renderOptIn(["glm-5.4"]);
    expect(
      screen.getByText("providerForm.modelFallback.ladderDisabled"),
    ).toBeInTheDocument();
  });

  it("stays quiet about the ladder while the opt-in is off", () => {
    ladder = {
      enabled: true,
      chains: [{ primaryModel: "glm-5.3", fallbackModels: ["gpt-5.6-sol"] }],
    };
    renderOptIn(["glm-5.4"], false);
    expect(screen.queryByRole("alert")).toBeNull();
    expect(
      screen.queryByText("providerForm.modelFallback.outboundModel"),
    ).toBeNull();
  });
});
