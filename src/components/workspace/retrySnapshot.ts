import type {
  ActivationRun,
  ConnectionSummary,
  WorkspaceSelection,
} from "@/lib/api/workspace";
import { parsePolicy } from "./draftStorage";

const key = "cc-switch-workspace-run-selections";
type RetrySnapshot = Pick<
  ActivationRun,
  "operationId" | "connectionId" | "revision"
> & {
  selections: WorkspaceSelection[];
};

function parseSelection(value: unknown): WorkspaceSelection | null {
  if (!value || typeof value !== "object") return null;
  const { appId, modelId, modelFallbackPolicy } =
    value as Partial<WorkspaceSelection>;
  if (
    (appId !== "codex" &&
      appId !== "claude" &&
      appId !== "claude-desktop" &&
      appId !== "hermes") ||
    typeof modelId !== "string" ||
    !modelId.trim() ||
    modelId.length > 1024
  )
    return null;
  if (modelFallbackPolicy == null) return { appId, modelId };
  const policy = parsePolicy(modelFallbackPolicy);
  return policy ? { appId, modelId, modelFallbackPolicy: policy } : null;
}

export function readRetrySnapshot(): RetrySnapshot | null {
  try {
    const raw = localStorage.getItem(key);
    if (!raw || raw.length > 2_000_000) return null;
    // Legacy arrays carry no operation identity and cannot safely be replayed.
    const { operationId, connectionId, revision, selections } = JSON.parse(
      raw,
    ) as RetrySnapshot;
    if (
      typeof operationId !== "string" ||
      !operationId ||
      typeof connectionId !== "string" ||
      !connectionId ||
      !Number.isSafeInteger(revision) ||
      !Array.isArray(selections) ||
      !selections.length ||
      selections.length > 4
    )
      return null;
    const parsed = selections.map(parseSelection);
    if (
      !parsed.every((item) => item !== null) ||
      new Set(parsed.map((item) => item.appId)).size !== parsed.length
    )
      return null;
    return {
      operationId,
      connectionId,
      revision,
      selections: parsed,
    };
  } catch {
    return null;
  }
}

export function saveRetrySnapshot(snapshot: RetrySnapshot) {
  try {
    localStorage.setItem(key, JSON.stringify(snapshot));
  } catch {
    // In-memory retries still work. An older entry cannot match the new operation ID.
  }
}

export function retryTargets(
  snapshot: RetrySnapshot | null,
  run: ActivationRun | null,
  connection: Pick<ConnectionSummary, "id" | "revision"> | undefined,
): WorkspaceSelection[] {
  if (
    !snapshot ||
    !run ||
    !connection ||
    run.state === "running" ||
    run.operationId !== snapshot.operationId ||
    run.connectionId !== snapshot.connectionId ||
    run.revision !== snapshot.revision ||
    run.connectionId !== connection.id ||
    run.revision !== connection.revision
  )
    return [];
  const failed = new Set(
    run.items
      .filter((item) => item.state === "failed")
      .map((item) => item.appId),
  );
  const matches = snapshot.selections.filter((item) => failed.has(item.appId));
  return matches.length === failed.size ? matches : [];
}
