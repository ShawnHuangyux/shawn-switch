import { afterEach, describe, expect, it, vi } from "vitest";
import {
  DRAFT_STORAGE_KEY,
  readDraftCache,
  writeDraftCache,
  type DraftCache,
  type ConnectionDraft,
} from "@/components/workspace/draftStorage";
const draft: ConnectionDraft = {
  models: { claude: "", codex: "draft", "claude-desktop": "", hermes: "" },
  enabled: {
    claude: false,
    codex: true,
    "claude-desktop": false,
    hermes: false,
  },
  policies: Object.fromEntries(
    ["claude", "codex", "claude-desktop", "hermes"].map((id) => [
      id,
      {
        enabled: true,
        chains: [{ primaryModel: "draft", fallbackModels: ["backup", ""] }],
      },
    ]),
  ) as ConnectionDraft["policies"],
};
const cache: DraftCache = { version: 1, selectedId: "a", drafts: { a: draft } };
afterEach(() => vi.restoreAllMocks());
describe("draft cache trust boundary", () => {
  it("refuses a schema-valid oversized write before overwriting readable drafts", () => {
    expect(writeDraftCache(cache)).toBe(true);
    const before = localStorage.getItem(DRAFT_STORAGE_KEY);
    const largeDraft: ConnectionDraft = {
      ...draft,
      policies: Object.fromEntries(
        Object.keys(draft.policies).map((id) => [
          id,
          {
            enabled: true,
            chains: Array.from({ length: 20 }, (_, index) => ({
              primaryModel: `primary-${index}`,
              fallbackModels: Array.from({ length: 30 }, () =>
                "m".repeat(1000),
              ),
            })),
          },
        ]),
      ) as ConnectionDraft["policies"],
    };
    const oversized = { ...cache, drafts: { a: largeDraft } };
    expect(JSON.stringify(oversized).length).toBeGreaterThan(2_000_000);
    expect(writeDraftCache(oversized)).toBe(false);
    expect(localStorage.getItem(DRAFT_STORAGE_KEY)).toBe(before);
    expect(readDraftCache()).toEqual(cache);
  });
  it.each(["count", "draft-id", "selected-id"])(
    "rejects unreadable %s writes without replacing existing storage",
    (kind) => {
      expect(writeDraftCache(cache)).toBe(true);
      const before = localStorage.getItem(DRAFT_STORAGE_KEY);
      const invalid =
        kind === "count"
          ? {
              ...cache,
              drafts: Object.fromEntries(
                Array.from({ length: 101 }, (_, i) => [`id-${i}`, draft]),
              ),
            }
          : kind === "draft-id"
            ? {
                ...cache,
                drafts: { ...cache.drafts, ["x".repeat(1025)]: draft },
              }
            : { ...cache, selectedId: "x".repeat(1025) };
      expect(writeDraftCache(invalid)).toBe(false);
      expect(localStorage.getItem(DRAFT_STORAGE_KEY)).toBe(before);
      expect(readDraftCache()).toEqual(cache);
    },
  );

  it("round-trips incomplete drafts while dropping extraneous secret fields", () => {
    const withSecrets = {
      ...cache,
      apiKey: "fake-secret",
      drafts: {
        a: { ...draft, apiKey: "fake-secret", baseUrl: "private-url" },
      },
    };
    expect(writeDraftCache(withSecrets)).toBe(true);
    expect(localStorage.getItem(DRAFT_STORAGE_KEY)).not.toMatch(
      /fake-secret|private-url/,
    );
    expect(readDraftCache()).toEqual(cache);
  });
  it.each([
    null,
    [],
    { ...draft, enabled: {} },
    { ...draft, models: { ...draft.models, codex: 12 } },
    { ...draft, models: { ...draft.models, hermes: 12 } },
    { ...draft, policies: { ...draft.policies, hermes: null } },
    {
      ...draft,
      policies: {
        ...draft.policies,
        codex: {
          enabled: true,
          chains: [{ primaryModel: 1, fallbackModels: [] }],
        },
      },
    },
    {
      ...draft,
      policies: {
        ...draft.policies,
        codex: {
          enabled: true,
          chains: [{ primaryModel: "m", fallbackModels: [false] }],
        },
      },
    },
  ])(
    "drops invalid entries but preserves valid neighboring drafts: %j",
    (invalid) => {
      localStorage.setItem(
        DRAFT_STORAGE_KEY,
        JSON.stringify({ ...cache, drafts: { a: draft, bad: invalid } }),
      );
      expect(readDraftCache()).toEqual(cache);
    },
  );
  it("handles denied reads and writes without crashing", () => {
    vi.spyOn(localStorage, "getItem").mockImplementation(() => {
      throw new Error("denied");
    });
    expect(readDraftCache().drafts).toEqual({});
    vi.spyOn(localStorage, "setItem").mockImplementation(() => {
      throw new Error("quota");
    });
    expect(writeDraftCache(cache)).toBe(false);
  });
  it("ignores oversized cached input", () => {
    localStorage.setItem(DRAFT_STORAGE_KEY, " ".repeat(2_000_001));
    expect(readDraftCache().drafts).toEqual({});
  });
});
