import { expect, it, vi } from "vitest";
import { render, screen } from "@testing-library/react";
import App from "@/App";
vi.mock("@/components/workspace/BusinessWorkspace", () => ({
  BusinessWorkspace: () => <div>workspace fixture</div>,
}));
vi.mock("@/components/DeepLinkImportDialog", () => ({
  DeepLinkImportDialog: () => <div>deep link listener fixture</div>,
}));
it("mounts the import listener during default workspace startup", () => {
  render(<App />);
  expect(screen.getByText("workspace fixture")).toBeInTheDocument();
  expect(screen.getByText("deep link listener fixture")).toBeInTheDocument();
});
