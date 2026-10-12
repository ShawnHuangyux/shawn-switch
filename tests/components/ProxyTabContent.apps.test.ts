import { describe, expect, it } from "vitest";
import { FAILOVER_APPS } from "@/components/settings/ProxyTabContent";

describe("ProxyTabContent failover apps", () => {
  it("only exposes applications with local routing support", () => {
    // Gemini CLI / Grok Build are surface-retired (trim v4 S1).
    expect(FAILOVER_APPS.map(({ id }) => id)).toEqual(["claude", "codex"]);
  });
});
