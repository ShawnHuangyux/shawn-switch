import { describe, expect, it } from "vitest";
import { FAILOVER_APPS } from "@/components/settings/ProxyTabContent";

describe("ProxyTabContent failover apps", () => {
  it("only exposes applications with local routing support", () => {
    // Gemini CLI / Grok Build are surface-retired (trim v4 S1).
    expect(FAILOVER_APPS.map(({ id }) => id)).toEqual(["claude", "codex"]);
  });
});

it("rejects retired apps for routing and model fallback", async () => {
  const { APP_IDS, isProxyAppId, supportsModelFallback } = await import(
    "@/config/appConfig"
  );
  expect(APP_IDS).toEqual(["claude", "claude-desktop", "codex"]);
  for (const app of ["gemini", "grokbuild"]) {
    expect(isProxyAppId(app)).toBe(false);
    expect(supportsModelFallback(app)).toBe(false);
  }
  expect(supportsModelFallback("claude")).toBe(true);
  expect(supportsModelFallback("codex", "custom")).toBe(true);
  expect(supportsModelFallback("codex", "official")).toBe(false);
});
