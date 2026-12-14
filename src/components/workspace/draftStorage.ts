import type { ModelFallbackPolicy, WorkspaceAppId } from "@/lib/api/workspace";

export const DRAFT_STORAGE_KEY = "cc-switch-workspace-drafts-v1";
const MAX_CACHE_LENGTH = 2_000_000;
const MAX_CONNECTION_DRAFTS = 100;
const appIds: WorkspaceAppId[] = [
  "claude",
  "codex",
  "claude-desktop",
  "hermes",
];
export type SavedPolicy = Omit<ModelFallbackPolicy, "chains"> & {
  chains: Array<{ primaryModel: string; fallbackModels: string[] }>;
};
export type ConnectionDraft = {
  models: Record<WorkspaceAppId, string>;
  policies: Record<WorkspaceAppId, SavedPolicy>;
  enabled: Record<WorkspaceAppId, boolean>;
};
export type DraftCache = {
  version: 1;
  selectedId: string;
  drafts: Record<string, ConnectionDraft>;
};
const emptyCache = (): DraftCache => ({
  version: 1,
  selectedId: "",
  drafts: {},
});
const object = (value: unknown): value is Record<string, unknown> =>
  typeof value === "object" && value !== null && !Array.isArray(value);
const model = (value: unknown): value is string =>
  typeof value === "string" && value.length <= 1024;
export function parsePolicy(value: unknown): SavedPolicy | null {
  if (
    !object(value) ||
    typeof value.enabled !== "boolean" ||
    !Array.isArray(value.chains) ||
    value.chains.length > 100
  )
    return null;
  const chains: SavedPolicy["chains"] = [];
  for (const chain of value.chains) {
    if (
      !object(chain) ||
      !model(chain.primaryModel) ||
      !Array.isArray(chain.fallbackModels) ||
      chain.fallbackModels.length > 100 ||
      !chain.fallbackModels.every(model)
    )
      return null;
    chains.push({
      primaryModel: chain.primaryModel,
      fallbackModels: [...chain.fallbackModels],
    });
  }
  return { enabled: value.enabled, chains };
}
function parseDraft(value: unknown): ConnectionDraft | null {
  if (
    !object(value) ||
    !object(value.models) ||
    !object(value.policies) ||
    !object(value.enabled)
  )
    return null;
  const { models, policies, enabled } = value;
  const entries = appIds.map((id) => {
    // v1 caches predating Hermes contain only the original three clients.
    // Migrate only wholly absent entries; malformed partial entries stay invalid.
    const legacyHermes =
      id === "hermes" &&
      !Object.hasOwn(models, id) &&
      !Object.hasOwn(policies, id) &&
      !Object.hasOwn(enabled, id);
    return {
      id,
      model: legacyHermes ? "" : models[id],
      policy: legacyHermes
        ? { enabled: false, chains: [] }
        : parsePolicy(policies[id]),
      enabled: legacyHermes ? false : enabled[id],
    };
  });
  if (
    entries.some(
      (e) => !model(e.model) || !e.policy || typeof e.enabled !== "boolean",
    )
  )
    return null;
  return {
    models: Object.fromEntries(
      entries.map((e) => [e.id, e.model]),
    ) as ConnectionDraft["models"],
    policies: Object.fromEntries(
      entries.map((e) => [e.id, e.policy]),
    ) as ConnectionDraft["policies"],
    enabled: Object.fromEntries(
      entries.map((e) => [e.id, e.enabled]),
    ) as ConnectionDraft["enabled"],
  };
}
export function readDraftCache(): DraftCache {
  try {
    const raw = localStorage.getItem(DRAFT_STORAGE_KEY);
    if (!raw || raw.length > MAX_CACHE_LENGTH) return emptyCache();
    const value: unknown = JSON.parse(raw);
    if (
      !object(value) ||
      value.version !== 1 ||
      !model(value.selectedId) ||
      !object(value.drafts)
    )
      return emptyCache();
    const drafts = Object.fromEntries(
      Object.entries(value.drafts)
        .slice(0, MAX_CONNECTION_DRAFTS)
        .flatMap(([id, draft]) => {
          const parsed = parseDraft(draft);
          return model(id) && parsed ? [[id, parsed]] : [];
        }),
    );
    return { version: 1, selectedId: value.selectedId, drafts };
  } catch {
    return emptyCache();
  }
}
export function writeDraftCache(cache: DraftCache): boolean {
  try {
    if (cache.version !== 1 || !model(cache.selectedId)) return false;
    const entries = Object.entries(cache.drafts);
    if (entries.length > MAX_CONNECTION_DRAFTS) return false;
    // Project the schema even on writes; never persist arbitrary extra fields.
    const projected: Array<[string, ConnectionDraft]> = [];
    for (const [id, value] of entries) {
      const parsed = parseDraft(value);
      if (!model(id) || !parsed) return false;
      projected.push([id, parsed]);
    }
    const serialized = JSON.stringify({
      version: 1,
      selectedId: cache.selectedId,
      drafts: Object.fromEntries(projected),
    });
    if (serialized.length > MAX_CACHE_LENGTH) return false;
    // Reject unreadable input before replacing the previous durable snapshot.
    localStorage.setItem(DRAFT_STORAGE_KEY, serialized);
    return true;
  } catch {
    return false;
  }
}
