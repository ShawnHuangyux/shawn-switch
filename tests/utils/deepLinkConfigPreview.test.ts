import { describe, expect, it } from "vitest";
import { parseDeepLinkConfigPreview } from "@/utils/deepLinkConfigPreview";

const encodeBase64 = (value: string) =>
  btoa(String.fromCharCode(...new TextEncoder().encode(value)));

const encodeUrlSafeBase64WithoutPadding = (value: string) =>
  encodeBase64(value)
    .replace(/\+/g, "-")
    .replace(/\//g, "_")
    .replace(/=+$/, "");

const codexConfig = `model_provider = "relay"
model = "gpt-5.6"

[model_providers.relay]
name = "Relay"
base_url = "https://relay.example/v1"
wire_api = "responses"
experimental_bearer_token = "secret-relay-key"
`;

const encodeCodex = (config: string) =>
  encodeBase64(JSON.stringify({ auth: {}, config }));

describe("parseDeepLinkConfigPreview", () => {
  it("previews URL-safe, unpadded, and space-normalized base64 config", () => {
    let payload = "";
    for (let shift = 0; shift < 12; shift += 1) {
      // Trailing whitespace is valid JSON and shifts the base64 alignment so
      // that both a "+" and "=" padding can appear in the encoded payload.
      payload = `${JSON.stringify({
        auth: {},
        config: `${codexConfig}\n# ${"p".repeat(shift)}🚀`,
      })}\n`;
      const candidate = encodeBase64(payload);
      if (candidate.includes("+") && /=+$/.test(candidate)) break;
    }
    const standard = encodeBase64(payload);
    const encoded = encodeUrlSafeBase64WithoutPadding(payload);
    const encodedWithSpaces = standard.replace(/\+/g, " ");
    expect(standard).toContain("+");
    expect(standard).toMatch(/=+$/);
    expect(encoded).toContain("-");
    expect(encoded).not.toMatch(/=$/);
    expect(encodedWithSpaces).toContain(" ");

    for (const config of [encoded, encodedWithSpaces]) {
      const preview = parseDeepLinkConfigPreview({
        app: "codex",
        config,
        configFormat: "json",
      });
      expect(preview?.type).toBe("codex");
      expect(preview?.tomlConfig).toContain("https://relay.example/v1");
      expect(preview?.tomlConfig).not.toContain("secret-relay-key");
    }
  });

  it("masks authentication headers in nested TOML", () => {
    const config = `${codexConfig}
[mcp_servers.example]
url = "https://mcp.example"
headers = { Authorization = "Bearer top-secret", Cookie = "session=secret", credential = "credential-secret", auth = "auth-secret", safe_header = "visible" }
`;
    const preview = parseDeepLinkConfigPreview({
      app: "codex",
      config: encodeCodex(config),
      configFormat: "json",
    });

    expect(preview?.tomlConfig).not.toContain("Bearer top-secret");
    expect(preview?.tomlConfig).not.toContain("session=secret");
    expect(preview?.tomlConfig).not.toContain("credential-secret");
    expect(preview?.tomlConfig).not.toContain("auth-secret");
    expect(preview?.tomlConfig).toContain("visible");
  });

  it("inherits sensitivity through nested tables and arrays of tables", () => {
    const config = `${codexConfig}
[model_providers.relay.auth]
value = "nested-auth-secret"
short = "tiny"
empty = ""
nested = { value = "inline-nested-secret" }

[[model_providers.relay.credentials]]
value = "array-table-secret"
`;
    const preview = parseDeepLinkConfigPreview({
      app: "codex",
      config: encodeCodex(config),
      configFormat: "json",
    });

    expect(preview?.tomlConfig).not.toContain("nested-auth-secret");
    expect(preview?.tomlConfig).not.toContain("inline-nested-secret");
    expect(preview?.tomlConfig).not.toContain("array-table-secret");
    expect(preview?.tomlConfig).toContain("nest************");
    expect(preview?.tomlConfig).toContain("inli************");
    expect(preview?.tomlConfig).toContain("arra************");
    expect(preview?.tomlConfig).toContain('short = "****"');
    expect(preview?.tomlConfig).toContain('empty = ""');
  });

  it("also masks secrets in Codex TOML previews", () => {
    const preview = parseDeepLinkConfigPreview({
      app: "codex",
      config: encodeBase64(
        JSON.stringify({
          auth: { OPENAI_API_KEY: "secret-auth-key" },
          config: 'experimental_bearer_token = "secret-config-key"',
        }),
      ),
      configFormat: "json",
    });

    expect(preview?.type).toBe("codex");
    expect(preview?.tomlConfig).not.toContain("secret-config-key");
  });

  it("returns no preview for surface-retired apps", () => {
    for (const app of ["gemini", "grokbuild"] as const) {
      expect(
        parseDeepLinkConfigPreview({
          app,
          config: encodeBase64(JSON.stringify({ config: codexConfig })),
          configFormat: "json",
        }),
      ).toBeNull();
    }
  });
});
