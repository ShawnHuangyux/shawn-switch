import { beforeEach, describe, expect, it, vi } from "vitest";
import { invoke } from "@tauri-apps/api/core";
import { workspaceApi } from "@/lib/api/workspace";

vi.mock("@tauri-apps/api/core", () => ({ invoke: vi.fn() }));
beforeEach(() => vi.clearAllMocks());

describe("workspace launch IPC", () => {
  it("keeps ordinary launch non-restarting when legacy callers omit the new argument", async () => {
    await workspaceApi.launch("codex");
    expect(invoke).toHaveBeenCalledWith("workspace_launch", {
      appId: "codex",
      workspace: null,
      restart: false,
    });
  });
  it("passes explicit restart intent and the project directory as separate values", async () => {
    await workspaceApi.launch("claude", "C:\\project & work", true);
    expect(invoke).toHaveBeenCalledWith("workspace_launch", {
      appId: "claude",
      workspace: "C:\\project & work",
      restart: true,
    });
  });
});

describe("workspace reliability IPC", () => {
  it("passes the applied binding generation, not a draft model", async () => {
    await workspaceApi.reliability("codex", "connection", 3, "operation");
    expect(invoke).toHaveBeenCalledWith("workspace_reliability", {
      appId: "codex",
      connectionId: "connection",
      appliedRevision: 3,
      expectedOperationId: "operation",
    });
  });
});
