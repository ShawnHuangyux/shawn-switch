import { fireEvent, render, screen } from "@testing-library/react";
import { describe, expect, it, vi } from "vitest";
import { AuthSettingsPanel } from "@/components/providers/AuthSettingsPanel";

vi.mock("@/components/providers/forms/CopilotAuthSection", () => ({
  CopilotAuthSection: () => <div>copilot-account-management</div>,
}));
vi.mock("@/components/providers/forms/CodexOAuthSection", () => ({
  CodexOAuthSection: () => <div>codex-account-management</div>,
}));
vi.mock("@/components/providers/forms/XaiOAuthSection", () => ({
  XaiOAuthSection: () => <div>xai-account-management</div>,
}));

const targets = [
  ["github_copilot", "GitHub Copilot", "copilot-account-management"],
  ["codex_oauth", "ChatGPT", "codex-account-management"],
  ["xai_oauth", "xAI (Grok)", "xai-account-management"],
] as const;

describe("provider account management panel", () => {
  it.each(targets)(
    "opens only the requested %s account management",
    (target, provider, content) => {
      const onClose = vi.fn();
      render(<AuthSettingsPanel target={target} onClose={onClose} />);

      expect(screen.getByRole("heading")).toHaveTextContent(provider);
      expect(screen.getByText(content)).toBeInTheDocument();
      for (const [otherTarget, , otherContent] of targets) {
        if (otherTarget !== target) {
          expect(screen.queryByText(otherContent)).not.toBeInTheDocument();
        }
      }
      expect(
        screen.queryByText("settings.authCenter.title"),
      ).not.toBeInTheDocument();

      fireEvent.click(screen.getByRole("button"));
      expect(onClose).toHaveBeenCalledTimes(1);
    },
  );

  it("does not render when no provider is selected", () => {
    render(<AuthSettingsPanel target={null} onClose={vi.fn()} />);

    expect(screen.queryByRole("heading")).not.toBeInTheDocument();
    for (const [, , content] of targets) {
      expect(screen.queryByText(content)).not.toBeInTheDocument();
    }
  });

  it("replaces the visible account management when the target changes", () => {
    const props = { onClose: vi.fn() };
    const { rerender } = render(
      <AuthSettingsPanel target="codex_oauth" {...props} />,
    );

    rerender(<AuthSettingsPanel target="github_copilot" {...props} />);

    expect(screen.getByText("copilot-account-management")).toBeInTheDocument();
    expect(
      screen.queryByText("codex-account-management"),
    ).not.toBeInTheDocument();
  });
});
