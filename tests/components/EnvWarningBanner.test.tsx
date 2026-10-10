import { render, screen, fireEvent } from "@testing-library/react";
import { describe, it, expect, vi } from "vitest";
import { EnvWarningBanner } from "@/components/env/EnvWarningBanner";

vi.mock("react-i18next", () => ({
  useTranslation: () => ({ t: (key: string) => key }),
}));

describe("EnvWarningBanner", () => {
  it("shows conflicts and manual guidance without destructive controls", () => {
    const onDismiss = vi.fn();
    render(
      <EnvWarningBanner
        conflicts={[
          {
            varName: "ANTHROPIC_BASE_URL",
            varValue: "http://x",
            sourceType: "system",
            sourcePath: "Process Environment",
          },
        ]}
        onDismiss={onDismiss}
      />,
    );
    fireEvent.click(screen.getByText("env.actions.expand"));
    expect(screen.getByText("ANTHROPIC_BASE_URL")).toBeTruthy();
    expect(screen.getByText("env.warning.manualResolution")).toBeTruthy();
    expect(screen.queryByText("env.actions.deleteSelected")).toBeNull();
    fireEvent.click(screen.getByLabelText("common.close"));
    expect(onDismiss).toHaveBeenCalledOnce();
  });

  it("labels registry and process sources, and shows shell config paths as-is", () => {
    render(
      <EnvWarningBanner
        conflicts={[
          {
            varName: "OPENAI_API_KEY",
            varValue: "sk-x",
            sourceType: "system",
            sourcePath: "HKEY_CURRENT_USER\\Environment",
          },
          {
            varName: "GEMINI_API_KEY",
            varValue: "g-x",
            sourceType: "system",
            sourcePath:
              "HKEY_LOCAL_MACHINE\\SYSTEM\\CurrentControlSet\\Control\\Session Manager\\Environment",
          },
          {
            varName: "ANTHROPIC_BASE_URL",
            varValue: "http://x",
            sourceType: "system",
            sourcePath: "Process Environment",
          },
          {
            varName: "ANTHROPIC_API_KEY",
            varValue: "a-x",
            sourceType: "file",
            sourcePath: "/home/u/.zshrc:12",
          },
        ]}
        onDismiss={vi.fn()}
      />,
    );
    fireEvent.click(screen.getByText("env.actions.expand"));
    expect(
      screen.getByText("env.field.source: env.source.userRegistry"),
    ).toBeTruthy();
    expect(
      screen.getByText("env.field.source: env.source.systemRegistry"),
    ).toBeTruthy();
    expect(
      screen.getByText("env.field.source: env.source.systemEnv"),
    ).toBeTruthy();
    expect(
      screen.getByText("env.field.source: /home/u/.zshrc:12"),
    ).toBeTruthy();
  });
});
