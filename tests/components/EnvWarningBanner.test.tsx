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
        conflicts={[{ varName: "ANTHROPIC_BASE_URL", varValue: "http://x", sourceType: "system", sourcePath: "Process Environment" }]}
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
});
