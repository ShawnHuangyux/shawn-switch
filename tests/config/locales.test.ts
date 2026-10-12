import { describe, expect, it } from "vitest";
import { createInstance } from "i18next";
import en from "@/i18n/locales/en.json";
import zh from "@/i18n/locales/zh.json";
import { riskI18nKey, type RiskKind } from "@/utils/deeplinkRisk";
import type { ModelFallbackValidationError } from "@/components/proxy/ModelFallbackLadderEditor";

function leafKeys(value: object, prefix = ""): string[] {
  return Object.entries(value).flatMap(([key, child]) =>
    typeof child === "object"
      ? leafKeys(child, `${prefix}${key}.`)
      : [`${prefix}${key}`],
  );
}

const validationErrors: ModelFallbackValidationError[] = [
  "tooManyChains",
  "primaryRequired",
  "duplicatePrimary",
  "tooManyCandidates",
  "fallbackRequired",
  "duplicateCandidate",
  "requiresFallback",
];
const risks: RiskKind[] = ["envHijack", "privateEndpoint", "shellCommand"];
const dynamicKeys = [
  ...validationErrors.map((error) => `proxy.modelFallback.validation.${error}`),
  ...["error", "warn", "info", "debug", "trace"].map(
    (level) => `settings.advanced.logConfig.levels.${level}`,
  ),
  ...risks.map(riskI18nKey),
  "apps.claudeCode",
  "apps.claudeDesktop",
  "apps.codex",
  "health.operational",
  "health.degraded",
  "health.circuitOpen",
  "notifications.switchSuccess",
  "notifications.codexRestartRequired",
  "notifications.claudeDesktopProxyRestartRequired",
  "notifications.claudeDesktopRestartRequired",
];

describe("trimmed locales", () => {
  it("keeps English and Chinese leaf keys aligned", () => {
    expect(leafKeys(en).sort()).toEqual(leafKeys(zh).sort());
  });
  it.each(["en", "zh"])(
    "resolves dynamic keys in %s without fallback",
    async (lng) => {
      const translator = createInstance();
      await translator.init({
        lng,
        fallbackLng: false,
        resources: { en: { translation: en }, zh: { translation: zh } },
      });
      for (const key of dynamicKeys) {
        expect(translator.exists(key), key).toBe(true);
        expect(translator.t(key), key).not.toBe(key);
      }
    },
  );
});
