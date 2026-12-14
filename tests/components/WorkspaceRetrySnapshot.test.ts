import { afterEach, expect, it, vi } from "vitest";
import {
  readRetrySnapshot,
  retryTargets,
  saveRetrySnapshot,
} from "@/components/workspace/retrySnapshot";
import type { ActivationRun } from "@/lib/api/workspace";

const key = "cc-switch-workspace-run-selections";
const identity = { operationId: "op", connectionId: "c", revision: 3 };
const connection = { id: "c", revision: 3 };
const run: ActivationRun = {
  ...identity,
  state: "completed",
  items: [{ appId: "codex", state: "failed", code: "ERROR", message: "error" }],
};
const snapshot = {
  ...identity,
  selections: [
    { appId: "claude" as const, modelId: "working" },
    {
      appId: "codex" as const,
      modelId: "original",
      modelFallbackPolicy: {
        enabled: true,
        chains: [{ primaryModel: "original", fallbackModels: ["backup"] }],
      },
    },
  ],
};
afterEach(() => {
  vi.restoreAllMocks();
  localStorage.removeItem(key);
});
it("restores only the failed original model and its fallback chain", () => {
  saveRetrySnapshot(snapshot);
  const saved = readRetrySnapshot();
  expect(saved).toEqual(snapshot);
  expect(retryTargets(saved, run, connection)).toEqual([
    snapshot.selections[1],
  ]);
  for (const mismatch of [
    { operationId: "other" },
    { connectionId: "other" },
    { revision: 4 },
  ]) {
    expect(retryTargets({ ...snapshot, ...mismatch }, run, connection)).toEqual(
      [],
    );
  }
  expect(
    retryTargets(
      { ...snapshot, selections: [snapshot.selections[0]] },
      run,
      connection,
    ),
  ).toEqual([]);
});
it.each([
  "{",
  JSON.stringify(snapshot.selections),
  JSON.stringify({ ...snapshot, selections: [null] }),
  JSON.stringify({
    ...snapshot,
    selections: [{ appId: "other", modelId: "m" }],
  }),
  JSON.stringify({
    ...snapshot,
    selections: [{ appId: "codex", modelId: " " }],
  }),
  JSON.stringify({
    ...snapshot,
    selections: [snapshot.selections[0], snapshot.selections[0]],
  }),
  JSON.stringify({
    ...snapshot,
    selections: [
      {
        ...snapshot.selections[1],
        modelFallbackPolicy: { enabled: true, chains: [null] },
      },
    ],
  }),
])("rejects malformed or unbound cache %#", (raw) => {
  localStorage.setItem(key, raw);
  expect(readRetrySnapshot()).toBeNull();
});
it("keeps in-memory retry available when storage is blocked", () => {
  vi.spyOn(Storage.prototype, "setItem").mockImplementation(() => {
    throw new Error("quota");
  });
  expect(() => saveRetrySnapshot(snapshot)).not.toThrow();
  expect(retryTargets(snapshot, run, connection)).toHaveLength(1);
});
