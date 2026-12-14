import {
  type CSSProperties,
  useCallback,
  useEffect,
  useLayoutEffect,
  useMemo,
  useRef,
  useState,
} from "react";
import "./workspace.css";
import {
  ArrowDown,
  ArrowRight,
  ArrowUp,
  Check,
  Code2,
  Command,
  Copy,
  Eye,
  EyeOff,
  FolderOpen,
  Loader2,
  Monitor,
  Plus,
  RefreshCw,
  Terminal,
} from "lucide-react";
import { listen } from "@tauri-apps/api/event";
import { ask, open } from "@tauri-apps/plugin-dialog";
import { Button } from "@/components/ui/button";
import { copyText } from "@/lib/clipboard";
import { DRAG_REGION_ATTR, DRAG_REGION_STYLE, isMac } from "@/lib/platform";
import { settingsApi } from "@/lib/api/settings";
import { WorkspaceReliability } from "./WorkspaceReliability";
import { WorkspaceModelCombobox } from "./WorkspaceModelCombobox";
import { WorkspacePreferencesDialog } from "./WorkspacePreferencesDialog";
import {
  readRetrySnapshot,
  retryTargets,
  saveRetrySnapshot,
} from "./retrySnapshot";
import { boundedRead } from "./boundedRead";
import { sameRun, useRunPolling } from "./useRunPolling";
import { bindingPresentation } from "./bindingPresentation";
import { readDraftCache, writeDraftCache } from "./draftStorage";
import {
  ConnectionProtocolField,
  protocolFailureHint,
} from "./ConnectionProtocolField";
import {
  workspaceApi,
  type ActivationRun,
  type ConnectionSummary,
  type WorkspaceAppId,
  type WorkspaceClientStatus,
  type WorkspaceSelection,
  type WorkspaceStatus,
  type ModelFallbackPolicy,
} from "@/lib/api/workspace";

type Props = { onAdvanced?: () => void };
type EditableFallbackPolicy = Omit<ModelFallbackPolicy, "chains"> & {
  chains: Array<{ primaryModel: string; fallbackModels: string[] }>;
};
const normalizeFallbackPolicy = (
  policy?: ModelFallbackPolicy | null,
): EditableFallbackPolicy => ({
  ...policy,
  enabled: policy?.enabled ?? false,
  chains: (policy?.chains ?? []).map((chain) => ({
    ...chain,
    fallbackModels: [...(chain.fallbackModels ?? [])],
  })),
});
type Form = {
  id?: string;
  name: string;
  baseUrl: string;
  apiKey: string;
  protocol: "messages" | "chat" | "responses";
};
const apps: Array<{ id: WorkspaceAppId; label: string; short: string }> = [
  { id: "claude", label: "Claude Code", short: "CLI" },
  { id: "codex", label: "Codex", short: "IDE" },
  { id: "claude-desktop", label: "Claude Desktop", short: "桌面" },
  { id: "hermes", label: "Hermes", short: "CLI" },
];
const initialForm: Form = {
  name: "公司连接",
  baseUrl: "",
  apiKey: "",
  protocol: "messages",
};
const CLI_DIR_STORAGE_KEY = "cc-switch-workspace-cli-dir";
const readSavedCliWorkspace = (): string | null => {
  try {
    const saved = localStorage.getItem(CLI_DIR_STORAGE_KEY);
    return saved && saved.trim() ? saved : null;
  } catch {
    return null;
  }
};
const folderBasename = (dir: string): string =>
  dir
    .replace(/[\\/]+$/, "")
    .split(/[\\/]/)
    .pop() || dir;
const protocolBadgeText: Record<Form["protocol"], string> = {
  messages: "Messages",
  chat: "Chat",
  responses: "Responses",
};
const newOperation = (epoch: number) =>
  `workspace-${epoch}-${crypto.randomUUID()}`;
const errorText = (error: unknown) =>
  error instanceof Error ? error.message : String(error);

export function BusinessWorkspace(_props: Props) {
  const macOverlay = isMac();
  const [initialDraftCache] = useState(readDraftCache);
  const draftCache = useRef(initialDraftCache);
  const [draftOwner, setDraftOwner] = useState<string | null>(null);
  const [draftStorageFailed, setDraftStorageFailed] = useState(false);
  const [status, setStatus] = useState<WorkspaceStatus>({
    operationEpoch: 0,
    connections: [],
    clients: [],
    runs: [],
  });
  const [loading, setLoading] = useState(true);
  const [form, setForm] = useState<Form>(initialForm);
  const [showApiKey, setShowApiKey] = useState(false);
  const [editing, setEditing] = useState(false);
  const [editorOpen, setEditorOpen] = useState(false);
  const [editRevision, setEditRevision] = useState<number | null>(null);
  const [saving, setSaving] = useState(false);
  const [selectedConnectionId, setSelectedConnectionId] = useState(
    initialDraftCache.selectedId,
  );
  const [models, setModels] = useState<string[]>([]);
  const [modelMessage, setModelMessage] = useState<string | null>(null);
  const [modelLoading, setModelLoading] = useState(false);
  const [modelDrafts, setModelDrafts] = useState<
    Record<WorkspaceAppId, string>
  >({
    claude: "",
    codex: "",
    "claude-desktop": "",
    hermes: "",
  });
  const [enabled, setEnabled] = useState<Record<WorkspaceAppId, boolean>>({
    claude: true,
    codex: true,
    "claude-desktop": true,
    hermes: false,
  });
  const [fallbackPolicies, setFallbackPolicies] = useState<
    Record<WorkspaceAppId, EditableFallbackPolicy>
  >({
    claude: { enabled: false, chains: [] },
    codex: { enabled: false, chains: [] },
    "claude-desktop": { enabled: false, chains: [] },
    hermes: { enabled: false, chains: [] },
  });
  const clientSelectionInitialized = useRef(false);
  const [validation, setValidation] = useState<
    Record<string, { valid: boolean; message: string }>
  >({});
  const [validationHelpContext, setValidationHelpContext] = useState<
    string | null
  >(null);
  const [busy, setBusy] = useState(false);
  const [run, setRenderedRun] = useState<ActivationRun | null>(null);
  // IPC replies can arrive in the same render batch. Invalidate stale callbacks immediately.
  const currentRun = useRef<ActivationRun | null>(null);
  const setRun = useCallback((next: ActivationRun | null) => {
    currentRun.current = next;
    setRenderedRun(next);
  }, []);
  const [cancellingId, setCancellingId] = useState<string | null>(null);
  const pendingActivation = useRef<((run: ActivationRun) => void) | null>(null);
  const rejectedWithoutRecord = useRef<string | null>(null);
  const observedRun = useRef<string | null>(null);
  const [retrySnapshot, setRetrySnapshot] = useState(readRetrySnapshot);
  const modelRequest = useRef(0);
  const previousConnectionId = useRef<string | undefined>(undefined);
  const [error, setError] = useState<string | null>(null);
  const [feedback, setFeedback] = useState<string | null>(null);
  const [diagnostic, setDiagnostic] = useState<string | null>(null);
  const [copiedDiagnostic, setCopiedDiagnostic] = useState(false);
  const diagnosticPanel = useRef<HTMLElement>(null);
  useEffect(() => {
    setCopiedDiagnostic(false);
    if (diagnostic) diagnosticPanel.current?.focus();
  }, [diagnostic]);
  useEffect(() => {
    if (!copiedDiagnostic) return;
    const timer = window.setTimeout(() => setCopiedDiagnostic(false), 2000);
    return () => window.clearTimeout(timer);
  }, [copiedDiagnostic]);

  const [launching, setLaunching] = useState<WorkspaceAppId | null>(null);
  const [statusUncertain, setStatusUncertain] = useState(false);
  const [refreshingStatus, setRefreshingStatus] = useState(false);
  const operationBusy =
    busy || run?.state === "running" || launching !== null || refreshingStatus;
  const configurationBlocked =
    operationBusy ||
    saving ||
    editorOpen ||
    statusUncertain ||
    loading ||
    (Boolean(selectedConnectionId) && draftOwner !== selectedConnectionId);
  const [cliWorkspace, setCliWorkspace] = useState<string | null>(
    readSavedCliWorkspace,
  );

  const persistCliWorkspace = (picked: string) => {
    setCliWorkspace(picked);
    try {
      localStorage.setItem(CLI_DIR_STORAGE_KEY, picked);
    } catch {
      // Ignore browser storage quota errors
    }
  };

  const statusRequest = useRef(0);
  const refresh = useCallback(
    async (background = false) => {
      const request = ++statusRequest.current;
      const superseded = () => background && statusRequest.current !== request;
      try {
        const next = await boundedRead(workspaceApi.status(), 10000);
        if (superseded()) return { status: null, error: null };
        setStatus(next);
        setStatusUncertain(false);
        if (next.clients.length && !clientSelectionInitialized.current) {
          clientSelectionInitialized.current = true;
          setEnabled(
            Object.fromEntries(
              apps.map(({ id }) => [
                id,
                next.clients.find((client) => client.appId === id)?.installed ??
                  false,
              ]),
            ) as Record<WorkspaceAppId, boolean>,
          );
        }
        if (!next.connections.length) setEditorOpen(true);
        if (!currentRun.current)
          setRun(next.runs[next.runs.length - 1] ?? null);
        setSelectedConnectionId((current) =>
          next.connections.some((c) => c.id === current)
            ? current
            : next.connections[0]?.id || "",
        );
        return { status: next, error: null };
      } catch (e) {
        if (superseded()) return { status: null, error: null };
        const message = errorText(e);
        setStatusUncertain(true);
        setError(message);
        return { status: null, error: message };
      } finally {
        setLoading(false);
      }
    },
    [setRun],
  );

  useEffect(() => {
    void refresh();
  }, [refresh]);

  // Synchronize workspace status when restored from tray/background or switched via tray/deeplink.
  const syncState = {
    loading,
    saving,
    editorOpen,
    operationBusy,
    statusUncertain,
    selectedConnectionId,
    canSelectImport:
      !saving &&
      !operationBusy &&
      !statusUncertain &&
      (!editorOpen || (!status.connections.length && form === initialForm)),
  };
  const idleSyncStateRef = useRef(syncState);
  idleSyncStateRef.current = syncState;

  useEffect(() => {
    let wasHidden = document.visibilityState === "hidden";
    const syncWhenIdle = () => {
      const current = idleSyncStateRef.current;
      if (
        current.loading ||
        current.saving ||
        current.editorOpen ||
        current.operationBusy ||
        current.statusUncertain
      ) {
        return;
      }
      void refresh(true);
    };

    const handleVisibility = () => {
      if (document.visibilityState === "hidden") {
        wasHidden = true;
        return;
      }
      if (wasHidden && document.visibilityState === "visible") {
        wasHidden = false;
        syncWhenIdle();
      }
    };

    let importSequence = 0;
    const handleDeeplinkImport = (event: Event) => {
      const detail = (
        event as CustomEvent<{
          connectionId?: string;
          app?: string;
          model?: string;
        }>
      ).detail;
      if (!detail?.connectionId) return;
      statusRequest.current += 1;
      const connectionId = detail.connectionId;
      const atImport = idleSyncStateRef.current;
      const sequence = ++importSequence;
      void workspaceApi
        .status()
        .then((snapshot) => {
          if (disposed) return;
          const imported = snapshot.connections.find(
            (item) => item.id === connectionId,
          );
          if (!imported) return;
          if (
            detail.model &&
            detail.app &&
            apps.some((item) => item.id === detail.app)
          ) {
            const appId = detail.app as WorkspaceAppId;
            const existing = draftCache.current.drafts[connectionId];
            draftCache.current = {
              ...draftCache.current,
              drafts: {
                ...draftCache.current.drafts,
                [connectionId]: {
                  models: {
                    ...(existing?.models ?? {
                      claude: "",
                      codex: "",
                      "claude-desktop": "",
                      hermes: "",
                    }),
                    [appId]: detail.model,
                  },
                  policies: existing?.policies ?? {
                    claude: { enabled: false, chains: [] },
                    codex: { enabled: false, chains: [] },
                    "claude-desktop": { enabled: false, chains: [] },
                    hermes: { enabled: false, chains: [] },
                  },
                  enabled:
                    existing?.enabled ??
                    (Object.fromEntries(
                      apps.map(({ id }) => [
                        id,
                        Boolean(
                          snapshot.clients.find((c) => c.appId === id)
                            ?.installed,
                        ),
                      ]),
                    ) as Record<WorkspaceAppId, boolean>),
                },
              },
            };
          }
          // This notification only adds a connection. A full status replacement
          // would also replay client state from before a concurrent save or launch.
          setStatus((current) =>
            current.connections.some((item) => item.id === connectionId)
              ? current
              : { ...current, connections: [...current.connections, imported] },
          );
          const latest = idleSyncStateRef.current;
          if (
            sequence === importSequence &&
            atImport.canSelectImport &&
            latest.canSelectImport &&
            atImport.selectedConnectionId === latest.selectedConnectionId
          ) {
            setSelectedConnectionId(connectionId);
            setEditorOpen(false);
          }
        })
        .catch((err: unknown) => {
          if (!disposed) setError(errorText(err));
        });
    };

    document.addEventListener("visibilitychange", handleVisibility);
    window.addEventListener(
      "ccswitch:workspace-deeplink-imported",
      handleDeeplinkImport,
    );

    let unlistenSwitched: (() => void) | undefined;
    let disposed = false;
    try {
      const maybePromise = listen("provider-switched", () => {
        if (!disposed) syncWhenIdle();
      });
      if (maybePromise && typeof maybePromise.then === "function") {
        void maybePromise
          .then((fn) => {
            if (disposed) fn();
            else unlistenSwitched = fn;
          })
          .catch(() => {});
      }
    } catch {
      // Ignore in test environments without Tauri event bridge
    }

    return () => {
      disposed = true;
      unlistenSwitched?.();
      document.removeEventListener("visibilitychange", handleVisibility);
      window.removeEventListener(
        "ccswitch:workspace-deeplink-imported",
        handleDeeplinkImport,
      );
    };
  }, [refresh]);

  const readStatusAgain = async () => {
    if (operationBusy || saving) return;
    setRefreshingStatus(true);
    try {
      const { error: syncError } = await refresh();
      if (!syncError) setError(null);
    } finally {
      setRefreshingStatus(false);
    }
  };

  const connection = useMemo(
    () =>
      status.connections.find((item) => item.id === selectedConnectionId) ??
      status.connections[0],
    [status.connections, selectedConnectionId],
  );
  const clients = useMemo(
    () =>
      apps.map(
        ({ id }) =>
          status.clients.find((client) => client.appId === id) ??
          ({
            appId: id,
            installed: false,
            version: null,
            state: "not_installed",
            modelId: null,
            connectionId: null,
            appliedRevision: null,
            message: null,
            actions: [],
          } as WorkspaceClientStatus),
      ),
    [status.clients],
  );
  const selectionFor = useCallback(
    (id: WorkspaceAppId): WorkspaceSelection => ({
      appId: id,
      modelId: modelDrafts[id],
      ...(fallbackPolicies[id].enabled
        ? { modelFallbackPolicy: fallbackPolicies[id] }
        : {}),
    }),
    [modelDrafts, fallbackPolicies],
  );
  const selections = useMemo(
    () =>
      apps.filter(({ id }) => enabled[id]).map(({ id }) => selectionFor(id)),
    [selectionFor, enabled],
  );
  const retrySelections = retryTargets(retrySnapshot, run, connection);
  const selectedRunNeedsAttention =
    run?.connectionId === connection?.id &&
    run?.revision === connection?.revision &&
    (run?.state === "cancelled" ||
      run?.state === "needs_recovery" ||
      run?.items.some(
        (item) => item.state !== "succeeded" && enabled[item.appId],
      ));
  // Only confirmed bindings matching every selected draft advance to launch.
  const readyToOpen =
    Boolean(connection) &&
    !configurationBlocked &&
    !selectedRunNeedsAttention &&
    selections.length > 0 &&
    selections.every(({ appId, modelId }) => {
      const client = clients.find((item) => item.appId === appId);
      return (
        client &&
        client.installed &&
        isLaunchable(client) &&
        Boolean(modelId.trim()) &&
        !bindingPresentation(
          client,
          connection,
          status.connections,
          modelId,
          fallbackPolicies[appId],
          loading || statusUncertain,
        ).differs
      );
    });
  const validationRequest = useRef(0);
  const validationContext = JSON.stringify([
    connection?.id,
    connection?.revision,
    selections,
  ]);
  const latestValidationContext = useRef(validationContext);
  latestValidationContext.current = validationContext;

  const loadModels = async (c = connection) => {
    if (!c) return;
    const request = ++modelRequest.current;
    setModelLoading(true);
    setModelMessage(null);
    try {
      const result = await workspaceApi.models(c.id, c.revision);
      if (request !== modelRequest.current) return;
      setModels(result.models);
      setModelMessage(result.message);
    } catch (e) {
      if (request !== modelRequest.current) return;
      setModels([]);
      setModelMessage(`模型列表暂不可用：${errorText(e)}`);
    } finally {
      if (request === modelRequest.current) setModelLoading(false);
    }
  };
  useEffect(() => {
    // A changed connection/revision needs a fresh catalog; opening its editor
    // must not discard the existing catalog or the independent model drafts.
    setModels([]);
    if (connection) void loadModels(connection);
  }, [connection?.id, connection?.revision]);
  useLayoutEffect(() => {
    if (previousConnectionId.current === connection?.id) return;
    previousConnectionId.current = connection?.id;
    if (!connection) return;
    const cached = Object.hasOwn(draftCache.current.drafts, connection.id)
      ? draftCache.current.drafts[connection.id]
      : undefined;
    if (cached) {
      setModelDrafts(cached.models);
      setFallbackPolicies(cached.policies);
      setEnabled(
        Object.fromEntries(
          apps.map(({ id }) => [
            id,
            cached.enabled[id] &&
              (!status.clients.length ||
                Boolean(clients.find((c) => c.appId === id)?.installed)),
          ]),
        ) as Record<WorkspaceAppId, boolean>,
      );
      setDraftOwner(connection.id);
      setValidation({});
      return;
    }
    // Hydrate once per connection. Discovery and status refreshes must not
    // overwrite a draft, including an intentionally cleared input.
    const connectionClients = apps.map(({ id }) => {
      const client = clients.find((item) => item.appId === id);
      const matchesConnection =
        connection?.id &&
        (client?.connectionId === connection.id ||
          // Older records without ownership are unambiguous only with one connection.
          (client?.connectionId == null && status.connections.length === 1));
      return { id, client: matchesConnection ? client : undefined };
    });
    setModelDrafts(
      Object.fromEntries(
        connectionClients.map(({ id, client }) => [id, client?.modelId ?? ""]),
      ) as Record<WorkspaceAppId, string>,
    );
    setFallbackPolicies(
      Object.fromEntries(
        connectionClients.map(({ id, client }) => [
          id,
          normalizeFallbackPolicy(client?.modelFallbackPolicy),
        ]),
      ) as Record<WorkspaceAppId, EditableFallbackPolicy>,
    );
    setValidation({});
    if (status.clients.length) {
      setEnabled(
        Object.fromEntries(
          apps.map(({ id }) => [
            id,
            Boolean(clients.find((c) => c.appId === id)?.installed),
          ]),
        ) as Record<WorkspaceAppId, boolean>,
      );
    }
    setDraftOwner(connection.id);
  }, [connection?.id, clients, status.connections.length]);
  useEffect(() => {
    // Hydration and persistence run in separate renders. Never store the old
    // connection's still-rendered values under the newly selected connection.
    if (
      loading ||
      statusUncertain ||
      !connection ||
      draftOwner !== connection.id
    )
      return;
    const drafts = Object.fromEntries(
      Object.entries(draftCache.current.drafts).filter(([id]) =>
        status.connections.some((c) => c.id === id),
      ),
    );
    const next = {
      version: 1 as const,
      selectedId: connection.id,
      drafts: {
        ...drafts,
        [connection.id]: {
          models: modelDrafts,
          policies: fallbackPolicies,
          enabled,
        },
      },
    };
    draftCache.current = next;
    setDraftStorageFailed(!writeDraftCache(next));
  }, [
    connection?.id,
    draftOwner,
    modelDrafts,
    fallbackPolicies,
    enabled,
    loading,
    statusUncertain,
    status.connections,
  ]);
  useEffect(() => {
    validationRequest.current += 1;
    setValidationHelpContext(null);
    setValidation({});
    setFeedback((current) =>
      current === "验证通过，可应用配置。" ||
      current === "部分客户端验证未通过，请查看各行提示。"
        ? null
        : current,
    );
  }, [
    modelDrafts,
    connection?.id,
    connection?.revision,
    fallbackPolicies,
    enabled,
  ]);
  const mayConfirmMissing = (id: string) =>
    rejectedWithoutRecord.current === id && observedRun.current !== id;
  const receiveRun = async (next: ActivationRun | null) => {
    const current = currentRun.current;
    if (current?.state !== "running") return;
    if (next) {
      if (!sameRun(current, next)) return;
      observedRun.current = next.operationId;
      const result = journalProgress(
        next,
        retrySnapshot?.operationId === next.operationId
          ? retrySnapshot.selections
          : [],
      );
      setRun(result);
      if (result.state === "running") return;
      if (pendingActivation.current) {
        pendingActivation.current(result);
        return;
      }
      setError(null);
      setFeedback(activationFeedback(result));
    } else {
      if (!mayConfirmMissing(current.operationId) || pendingActivation.current)
        return;
      setRun(null);
      setFeedback("后端未建立此操作，可刷新配置后重试。");
    }
    setRefreshingStatus(true);
    try {
      await refresh();
    } finally {
      setRefreshingStatus(false);
    }
  };
  const polling = useRunPolling(run, receiveRun, mayConfirmMissing);

  const openEditor = (c?: ConnectionSummary) => {
    if (operationBusy || saving || statusUncertain) return;
    // A background read started before this edit can contain an older revision.
    statusRequest.current += 1;
    validationRequest.current += 1;
    setValidationHelpContext(null);
    setShowApiKey(false);
    setEditing(Boolean(c));
    setEditorOpen(true);
    setEditRevision(c?.revision ?? null);
    setForm(
      c
        ? {
            id: c.id,
            name: c.name,
            baseUrl: c.baseUrl,
            apiKey: "",
            protocol: c.protocol,
          }
        : initialForm,
    );
    setError(null);
    setFeedback(null);
    setValidation({});
  };
  const save = async () => {
    if (operationBusy || saving || statusUncertain) return;
    if (!form.name.trim() || !form.baseUrl.trim()) {
      setError("请填写连接名称和服务地址");
      return;
    }
    setSaving(true);
    validationRequest.current += 1;
    setError(null);
    const trimmedKey = form.apiKey.trim();
    try {
      const saved = await workspaceApi.save(
        {
          ...form,
          name: form.name.trim(),
          baseUrl: form.baseUrl.trim(),
          apiKey: trimmedKey || undefined,
        },
        editRevision,
      );
      setStatus((current) => ({
        ...current,
        connections: editing
          ? current.connections.map((item) =>
              item.id === saved.id ? saved : item,
            )
          : [...current.connections, saved],
      }));
      setSelectedConnectionId(saved.id);
      setEditing(false);
      setEditorOpen(false);
      setShowApiKey(false);
      setForm(initialForm);
      setFeedback("连接已保存；密钥仅用于后端配置，不会回显。");
      setValidation({});
    } catch (e) {
      setError(errorText(e));
    } finally {
      setSaving(false);
    }
  };
  const validate = async () => {
    if (configurationBlocked) return;
    if (
      !connection ||
      !selections.length ||
      selections.some((item) => !item.modelId.trim())
    ) {
      setError("请选择客户端并为其填写模型 ID");
      return;
    }
    setBusy(true);
    setError(null);
    setValidation({});
    setFeedback("正在按客户端发送有限验证请求…");
    setValidationHelpContext(null);
    const request = ++validationRequest.current;
    const context = validationContext;
    const isCurrent = () =>
      request === validationRequest.current &&
      context === latestValidationContext.current;
    try {
      const results = await workspaceApi.validate(
        connection.id,
        connection.revision,
        selections,
      );
      if (!isCurrent()) return;
      setValidation(
        Object.fromEntries(
          results.map((result) => [
            result.appId,
            { valid: result.valid, message: result.message },
          ]),
        ),
      );
      setFeedback(
        results.length === selections.length &&
          results.every((item) => item.valid)
          ? "验证通过，可应用配置。"
          : "部分客户端验证未通过，请查看各行提示。",
      );
    } catch (e) {
      if (isCurrent()) {
        setFeedback(null);
        setValidationHelpContext(context);
        setError(errorText(e));
      }
    } finally {
      setBusy(false);
    }
  };
  const recoverActivation = async (
    expected: ActivationRun,
    error: unknown,
    confirmed: Promise<ActivationRun>,
    target: WorkspaceSelection[],
  ) => {
    rejectedWithoutRecord.current = expected.operationId;
    setError(errorText(error));
    let persisted: ActivationRun | null;
    try {
      persisted = await Promise.race([
        confirmed,
        polling.readRun(expected.operationId),
      ]);
      if (persisted && !sameRun(expected, persisted))
        throw new Error("操作记录不匹配");
    } catch {
      setFeedback("暂时无法确认操作结果，正在继续查询；确认前不能重复应用。");
      return;
    }
    const latest = currentRun.current;
    if (latest && sameRun(latest, expected) && latest.state !== "running")
      persisted = latest;
    if (persisted) {
      observedRun.current = persisted.operationId;
      persisted = journalProgress(persisted, target);
    }
    setRun(persisted);
    if (persisted?.state === "running") {
      setFeedback("已查询到后端操作记录，请查看操作状态。");
      return;
    }
    if (persisted) setError(null);
    setFeedback(
      persisted
        ? activationFeedback(persisted)
        : "后端未建立此操作，可刷新配置后重试。",
    );
    const { error: syncError } = await refresh();
    if (syncError) {
      setFeedback(null);
      setError(`${errorText(error)}；状态同步失败：${syncError}`);
    }
  };
  const activate = async (onlyFailed = false, card?: WorkspaceSelection) => {
    if (configurationBlocked) return;
    if (!connection) {
      setError("请先保存一个连接");
      return;
    }
    const target = card ? [card] : onlyFailed ? retrySelections : selections;
    if (!target.length) {
      setError(
        onlyFailed ? "没有可重试的失败项" : "请选择客户端并为其填写模型 ID",
      );
      return;
    }
    for (const selection of target) {
      if (!selection.modelId.trim()) {
        setError("所选客户端必须分别填写模型 ID");
        return;
      }
    }
    setBusy(true);
    setError(null);
    setFeedback(
      onlyFailed
        ? "仅重试失败项并检查实际路由…"
        : "正在应用配置并检查实际路由…",
    );
    const operationId = newOperation(status.operationEpoch);
    const { id: connectionId, revision } = connection;
    const snapshot = {
      operationId,
      connectionId,
      revision,
      selections: target,
    };
    setRetrySnapshot(snapshot);
    saveRetrySnapshot(snapshot);
    const expected: ActivationRun = {
      operationId,
      connectionId,
      revision,
      state: "running",
      items: [],
    };
    setRun(expected);
    const confirmed = new Promise<ActivationRun>((finish) => {
      pendingActivation.current = finish;
    });
    try {
      // An authoritative journal result can finish an operation even if its
      // original IPC never returns. Only a direct reply may continue a launch.
      const { next, direct } = await Promise.race([
        workspaceApi
          .activate(operationId, connectionId, revision, target)
          .then((next) => ({ next, direct: true })),
        confirmed.then(async (next) => {
          // A normal IPC reply can arrive just after the journal commit.
          if (card && next.state === "completed")
            await new Promise((resolve) => window.setTimeout(resolve, 500));
          return { next, direct: false };
        }),
      ]);
      setRun(next);
      setFeedback(activationFeedback(next));
      if (next.state === "running") return;
      const synced = await refresh();
      if (!synced.status) {
        setFeedback(null);
        setError(`配置已提交；状态同步失败：${synced.error}`);
      } else if (
        direct &&
        next.state === "completed" &&
        next.items.some(
          (item) => item.appId === card?.appId && item.state === "succeeded",
        )
      ) {
        return synced.status;
      }
    } catch (e) {
      await recoverActivation(expected, e, confirmed, target);
    } finally {
      pendingActivation.current = null;
      setBusy(false);
    }
  };
  const cancel = async () => {
    if (run?.state !== "running" || cancellingId === run.operationId) return;
    const { operationId } = run;
    const isCurrent = () =>
      currentRun.current?.operationId === operationId &&
      currentRun.current.state === "running";
    setCancellingId(operationId);
    setError(null);
    try {
      const next = await workspaceApi.cancel(operationId);
      if (!isCurrent()) return;
      if (!next || !sameRun(next, run)) {
        setCancellingId(null);
        setFeedback("未确认取消，请查看操作状态或重试。");
      } else if (next.state === "running") {
        observedRun.current = next.operationId;
        setFeedback("已请求取消，后端将在安全边界停止。");
      } else {
        await receiveRun(next);
      }
    } catch (e) {
      if (!isCurrent()) return;
      setCancellingId(null);
      setError(errorText(e));
    }
  };
  const launch = async (
    appId: WorkspaceAppId,
    card?: WorkspaceSelection,
    presetWorkspace?: string,
    onOutcome?: (message: string) => void,
    confirmedRestarts: readonly WorkspaceAppId[] = [],
  ): Promise<boolean> => {
    if (configurationBlocked) return false;
    setLaunching(appId);
    setError(null);
    if (!onOutcome) setFeedback(null);
    let requested = false;
    const appName = label(appId);
    try {
      let workspace: string | null = null;
      if (appId === "claude") {
        if (presetWorkspace) {
          workspace = presetWorkspace;
        } else {
          const picked = await open({
            directory: true,
            multiple: false,
            title: "选择 Claude Code 项目目录",
            ...(cliWorkspace ? { defaultPath: cliWorkspace } : {}),
          });
          if (typeof picked !== "string") {
            onOutcome?.(`${appName}：已跳过（未选择项目目录）`);
            return Boolean(onOutcome);
          }
          workspace = picked;
          persistCliWorkspace(picked);
        }
      }
      let restart =
        clients.find((client) => client.appId === appId)?.state ===
        "restart_required";
      if (card) {
        const applied = await activate(false, card);
        if (!applied) return false;
        const client = applied.clients.find((item) => item.appId === appId);
        if (
          !client ||
          !client.installed ||
          !isLaunchable(client) ||
          bindingPresentation(
            client,
            connection,
            applied.connections,
            card.modelId,
            card.modelFallbackPolicy ?? { enabled: false, chains: [] },
            false,
          ).differs
        ) {
          setFeedback(null);
          setError(`未能确认 ${appName} 已应用所选配置，请刷新后重试。`);
          return false;
        }
        restart = client.state === "restart_required";
      }
      if (
        restart &&
        isDesktop(appId) &&
        !confirmedRestarts.includes(appId) &&
        !(await confirmRestart([appId], Boolean(card)))
      ) {
        setFeedback(
          card
            ? `配置已应用，下次重启 ${appName} 时生效。`
            : "已取消打开，客户端保持原状。",
        );
        return false;
      }
      requested = true;
      const result = await workspaceApi.launch(appId, workspace, restart);
      const singleMessage = result.launched
        ? `启动请求已提交（不代表模型回答成功）：${result.message}`
        : result.message;
      if (onOutcome) {
        onOutcome(`${appName}：${singleMessage}`);
      } else {
        setFeedback(singleMessage);
      }
      const { error: syncError } = await refresh();
      if (syncError) {
        setError(
          `状态同步失败：${syncError}${result.launched ? "。请先重新读取状态，请勿重复启动。" : ""}`,
        );
        return false;
      }
      return true;
    } catch (e) {
      const syncError = requested ? (await refresh()).error : null;
      setError(
        syncError
          ? `${errorText(e)}；状态同步失败：${syncError}`
          : errorText(e),
      );
      return false;
    } finally {
      setLaunching(null);
    }
  };
  const openSelected = async () => {
    if (configurationBlocked) return;
    const targets = clients.filter(
      (client) => enabled[client.appId] && isLaunchable(client),
    );
    if (targets.length <= 1) {
      if (targets[0]) await launch(targets[0].appId);
      return;
    }
    setFeedback(null);
    const reportOutcome = (message: string) =>
      setFeedback((previous) =>
        previous ? `${previous}；${message}` : message,
      );
    const restarts = targets
      .filter(
        (client) =>
          client.state === "restart_required" && isDesktop(client.appId),
      )
      .map((client) => client.appId);
    setBusy(true);
    setError(null);
    try {
      if (restarts.length && !(await confirmRestart(restarts))) {
        setFeedback("已取消打开，客户端保持原状。");
        return;
      }
      for (const client of targets) {
        if (
          !(await launch(
            client.appId,
            undefined,
            undefined,
            reportOutcome,
            restarts,
          ))
        )
          break;
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const restore = async (client: WorkspaceClientStatus) => {
    // Recovery must remain available when an interrupted first setup has no
    // saved connection and therefore automatically opens the connection editor.
    if (operationBusy || saving || statusUncertain) return;
    if (client.appliedRevision == null && !client.actions.includes("restore"))
      return;
    try {
      setBusy(true);
      setError(null);
      setFeedback(`${label(client.appId)} 正在恢复此前配置…`);
      await workspaceApi.restore(
        client.appId,
        client.appliedRevision ?? 0,
        client.restoreOperationId ?? null,
      );
      setFeedback(`${label(client.appId)} 已恢复之前配置`);
      const { error: syncError } = await refresh();
      if (syncError) {
        setFeedback(null);
        setError(`恢复已提交；状态同步失败：${syncError}`);
      }
    } catch (e) {
      setError(errorText(e));
    } finally {
      setBusy(false);
    }
  };
  const diagnose = async () => {
    if (diagnosticPanel.current) {
      diagnosticPanel.current.focus();
      return;
    }
    try {
      setDiagnostic(await workspaceApi.diagnostics());
    } catch (e) {
      setError(errorText(e));
    }
  };
  const copyDiagnostic = async () => {
    if (!diagnostic) return;
    try {
      await copyText(diagnostic);
      setCopiedDiagnostic(true);
    } catch (e) {
      setError(errorText(e));
    }
  };

  const updateFallback = (
    appId: WorkspaceAppId,
    patch: Partial<EditableFallbackPolicy>,
  ) =>
    setFallbackPolicies((current) => ({
      ...current,
      [appId]: { ...current[appId], ...patch },
    }));
  const mainModelFor = (appId: WorkspaceAppId) => modelDrafts[appId];
  const changeModel = (appId: WorkspaceAppId, modelId: string) => {
    const previousPrimary = mainModelFor(appId).trim();
    setModelDrafts((current) => ({ ...current, [appId]: modelId }));
    if (previousPrimary === modelId.trim()) return;
    // Unfinished rows must not become invisible invalid entries after leaving
    // a primary. Preserve its definition and every non-empty backup model.
    setFallbackPolicies((current) => ({
      ...current,
      [appId]: {
        ...current[appId],
        chains: current[appId].chains.map((chain) =>
          chain.primaryModel.trim() === previousPrimary
            ? {
                ...chain,
                fallbackModels: chain.fallbackModels.filter((model) =>
                  model.trim(),
                ),
              }
            : chain,
        ),
      },
    }));
  };
  const fallbackModelsFor = (appId: WorkspaceAppId) =>
    fallbackPolicies[appId].chains.find(
      (chain) => chain.primaryModel.trim() === mainModelFor(appId).trim(),
    )?.fallbackModels ?? [];
  const setFallbackModels = (appId: WorkspaceAppId, fallbackModels: string[]) =>
    setFallbackPolicies((current) => {
      const primaryModel = mainModelFor(appId);
      if (!primaryModel.trim()) return current;
      const matches = (chain: EditableFallbackPolicy["chains"][number]) =>
        chain.primaryModel.trim() === primaryModel.trim();
      const chains = current[appId].chains;
      return {
        ...current,
        [appId]: {
          ...current[appId],
          chains: chains.some(matches)
            ? chains.map((chain) =>
                matches(chain) ? { ...chain, fallbackModels } : chain,
              )
            : [...chains, { primaryModel, fallbackModels }],
        },
      };
    });
  const addFallback = (appId: WorkspaceAppId) =>
    setFallbackModels(appId, [...fallbackModelsFor(appId), ""]);
  const moveFallback = (
    appId: WorkspaceAppId,
    fromIndex: number,
    toIndex: number,
  ) => {
    const currentList = [...fallbackModelsFor(appId)];
    if (
      fromIndex < 0 ||
      toIndex < 0 ||
      fromIndex >= currentList.length ||
      toIndex >= currentList.length
    ) {
      return;
    }
    const [item] = currentList.splice(fromIndex, 1);
    currentList.splice(toIndex, 0, item);
    setFallbackModels(appId, currentList);
  };

  return (
    <main className="workspace h-screen overflow-hidden bg-slate-50 text-slate-950 dark:bg-slate-950 dark:text-slate-50">
      {macOverlay && (
        <div
          className="fixed inset-x-0 top-0 z-50 h-7"
          {...DRAG_REGION_ATTR}
          style={DRAG_REGION_STYLE as CSSProperties}
        />
      )}
      <div
        className={`workspace-shell mx-auto flex h-full w-full max-w-5xl flex-col px-5 pb-3 sm:px-7 ${
          macOverlay ? "pt-9" : "pt-4"
        }`}
      >
        <header className="flex shrink-0 flex-wrap items-center justify-between gap-3">
          <div>
            <p className="text-xs font-semibold uppercase tracking-[0.2em] text-blue-600">
              CC SWITCH · WORKSPACE
            </p>
            <div className="mt-0.5 flex flex-wrap items-baseline gap-2.5">
              <h1 className="text-2xl font-semibold tracking-tight">
                公司连接工作台
              </h1>
              <p className="text-xs text-slate-500">
                连接你的模型，开始今天的工作。
              </p>
            </div>
          </div>
          <WorkspacePreferencesDialog disabled={operationBusy || saving} />
        </header>
        {error && (
          <div
            role="alert"
            className="shrink-0 rounded-xl border border-red-200 bg-red-50 px-4 py-2.5 text-sm text-red-700"
          >
            {error}
            {statusUncertain && (
              <Button
                className="ml-3"
                variant="outline"
                size="sm"
                disabled={operationBusy || saving}
                onClick={() => void readStatusAgain()}
              >
                {refreshingStatus ? "读取状态中…" : "重新读取状态"}
              </Button>
            )}
          </div>
        )}
        {feedback && (
          <div
            role="status"
            className="shrink-0 rounded-xl border border-blue-200 bg-blue-50 px-4 py-2.5 text-sm text-blue-700"
          >
            {feedback}
          </div>
        )}
        {clients.some(
          (client) =>
            client.appId !== "claude" && client.state === "restart_required",
        ) && (
          <p className="shrink-0 text-xs text-amber-800" role="note">
            重启前请先保存客户端中的未完成工作；如客户端提示退出确认，请在客户端处理。
          </p>
        )}
        {validationHelpContext === validationContext && connection && (
          <p role="note" className="shrink-0 text-xs text-amber-700">
            {protocolFailureHint(connection.protocol)}
          </p>
        )}
        {draftStorageFailed && (
          <p role="note" className="shrink-0 text-xs text-amber-700">
            无法保存本机草稿，当前仍可操作；关闭窗口后可能丢失选择。
          </p>
        )}
        <section className="workspace-content min-h-0 flex-1 space-y-3 overflow-y-auto overflow-x-hidden pr-1">
          <div
            data-editing={editorOpen}
            className="workspace-panel workspace-connection rounded-2xl border border-slate-200 bg-white shadow-sm dark:border-slate-800 dark:bg-slate-900"
          >
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="font-semibold">连接</h2>
                <p className="text-xs text-slate-500">
                  选择连接后，需应用到客户端才会更新配置。
                </p>
              </div>
              <div className="flex flex-wrap items-center gap-2">
                {connection && !editorOpen && (
                  <Button
                    size="sm"
                    variant="outline"
                    onClick={() => openEditor(connection)}
                    disabled={operationBusy || saving || statusUncertain}
                    aria-label="编辑连接"
                  >
                    编辑当前连接
                  </Button>
                )}
                <Button
                  size="sm"
                  onClick={() => openEditor()}
                  disabled={
                    operationBusy ||
                    saving ||
                    editorOpen ||
                    statusUncertain ||
                    loading
                  }
                >
                  新建连接
                </Button>
              </div>
            </div>
            {status.connections.length ? (
              <div className="mt-3 space-y-2">
                {status.connections
                  .filter((c) => c.id === connection?.id)
                  .map((c) => (
                    <div
                      key={c.id}
                      className="workspace-active-connection w-full rounded-xl border border-blue-500/70 bg-blue-50/70 text-left dark:border-blue-500/50 dark:bg-blue-950/30"
                    >
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <span className="font-medium">{c.name}</span>
                        <div className="flex items-center gap-2 text-xs text-slate-500">
                          <span className="rounded bg-white/80 px-1.5 py-0.5 font-mono text-[11px] dark:bg-slate-800">
                            {protocolBadgeText[c.protocol]}
                          </span>
                          <span>v{c.revision}</span>
                          <span
                            className={
                              c.credentialConfigured
                                ? "text-emerald-600 dark:text-emerald-400"
                                : "text-amber-600 dark:text-amber-400"
                            }
                          >
                            {c.credentialConfigured
                              ? "密钥已配置"
                              : "未配置密钥"}
                          </span>
                        </div>
                      </div>
                      <div className="mt-1 truncate text-xs text-slate-500">
                        {c.baseUrl}
                      </div>
                    </div>
                  ))}
                {status.connections.length > 1 && (
                  <details className="text-sm">
                    <summary className="cursor-pointer text-xs text-slate-500 hover:text-slate-700 dark:hover:text-slate-300">
                      其他连接（{status.connections.length - 1}）
                    </summary>
                    <div className="mt-2 flex flex-wrap gap-2">
                      {status.connections
                        .filter((c) => c.id !== connection?.id)
                        .map((c) => (
                          <Button
                            key={c.id}
                            variant="outline"
                            size="sm"
                            disabled={configurationBlocked}
                            onClick={() => setSelectedConnectionId(c.id)}
                          >
                            {c.name}
                          </Button>
                        ))}
                    </div>
                  </details>
                )}
              </div>
            ) : (
              <p className="mt-3 rounded-lg bg-slate-50 p-3 text-sm text-slate-500 dark:bg-slate-800/60">
                还没有连接。新建后即可绑定客户端。
              </p>
            )}
            {editorOpen && (
              <form
                className="mt-3 space-y-3 border-t border-slate-200 pt-3 dark:border-slate-800"
                onSubmit={(e) => {
                  e.preventDefault();
                  void save();
                }}
                onKeyDown={(e) => {
                  if (
                    e.key === "Escape" &&
                    !saving &&
                    status.connections.length > 0
                  ) {
                    e.preventDefault();
                    setEditorOpen(false);
                    setShowApiKey(false);
                    setForm(initialForm);
                  }
                }}
              >
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <label className="block text-sm">
                    名称
                    <input
                      aria-label="连接名称"
                      disabled={saving}
                      className="mt-1 w-full rounded-lg border border-slate-300 bg-white p-2 text-sm text-slate-900 dark:border-slate-700 dark:bg-slate-950 dark:text-slate-100"
                      value={form.name}
                      onChange={(e) =>
                        setForm({ ...form, name: e.target.value })
                      }
                    />
                  </label>
                  <label className="block text-sm">
                    服务地址
                    <input
                      aria-label="服务地址"
                      disabled={saving}
                      className="mt-1 w-full rounded-lg border border-slate-300 bg-white p-2 text-sm text-slate-900 dark:border-slate-700 dark:bg-slate-950 dark:text-slate-100"
                      placeholder="https://gateway.example/v1"
                      value={form.baseUrl}
                      onChange={(e) =>
                        setForm({ ...form, baseUrl: e.target.value })
                      }
                    />
                  </label>
                </div>
                <div className="grid grid-cols-1 gap-3 sm:grid-cols-2">
                  <label className="block text-sm">
                    访问密钥
                    <div className="relative mt-1 flex items-center">
                      <input
                        aria-label="访问密钥"
                        disabled={saving}
                        type={showApiKey ? "text" : "password"}
                        autoComplete="new-password"
                        placeholder={
                          editing
                            ? "编辑时留空以保留原密钥"
                            : "请输入网关访问密钥"
                        }
                        className="w-full rounded-lg border border-slate-300 bg-white p-2 pr-9 text-sm text-slate-900 dark:border-slate-700 dark:bg-slate-950 dark:text-slate-100"
                        value={form.apiKey}
                        onChange={(e) =>
                          setForm({ ...form, apiKey: e.target.value })
                        }
                      />
                      <button
                        type="button"
                        aria-label={
                          showApiKey ? "隐藏访问密钥" : "显示访问密钥"
                        }
                        onClick={() => setShowApiKey((prev) => !prev)}
                        className="absolute right-2 inline-flex h-6 w-6 items-center justify-center rounded text-slate-400 hover:text-slate-700 dark:hover:text-slate-200"
                      >
                        {showApiKey ? (
                          <EyeOff aria-hidden="true" size={15} />
                        ) : (
                          <Eye aria-hidden="true" size={15} />
                        )}
                      </button>
                    </div>
                  </label>
                  <ConnectionProtocolField
                    value={form.protocol}
                    onChange={(protocol) => setForm({ ...form, protocol })}
                    disabled={saving || operationBusy || statusUncertain}
                  />
                </div>
                <div className="flex gap-2">
                  <Button
                    type="submit"
                    className="flex-1"
                    disabled={saving || operationBusy || statusUncertain}
                  >
                    {saving ? "保存中…" : "保存连接"}
                  </Button>
                  {status.connections.length > 0 && (
                    <Button
                      type="button"
                      variant="ghost"
                      disabled={saving}
                      onClick={() => {
                        setEditorOpen(false);
                        setShowApiKey(false);
                        setForm(initialForm);
                      }}
                    >
                      取消
                    </Button>
                  )}
                </div>
              </form>
            )}
          </div>
          <div className="rounded-2xl border border-slate-200 bg-white p-4 shadow-sm dark:border-slate-800 dark:bg-slate-900">
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div>
                <h2 className="font-semibold">客户端绑定</h2>
                <p className="text-xs text-slate-500">
                  选择模型 → 检查并应用 →
                  打开客户端。模型草稿保存在本机，不会自动应用。
                </p>
              </div>
              <div className="flex items-center gap-2 text-xs text-slate-500">
                <span>
                  {modelLoading
                    ? "正在读取模型列表…"
                    : models.length
                      ? `可选模型：${models.length} 个；也可手动输入。`
                      : "模型列表为空，可手动输入模型 ID。"}
                </span>
                <Button
                  variant="ghost"
                  size="sm"
                  disabled={configurationBlocked || modelLoading || !connection}
                  onClick={() => void loadModels()}
                >
                  <RefreshCw
                    aria-hidden="true"
                    className={
                      modelLoading
                        ? "workspace-spinner h-3.5 w-3.5"
                        : "h-3.5 w-3.5"
                    }
                  />
                  刷新模型列表
                </Button>
              </div>
            </div>
            {modelMessage && (
              <p className="mt-1 break-all text-xs text-amber-600">
                {modelMessage} 可手动输入模型 ID。
              </p>
            )}
            <p
              className="workspace-next-step mt-2.5 text-sm text-blue-700 dark:text-blue-300"
              aria-live="polite"
            >
              {statusUncertain
                ? "请先重新读取状态，确认配置结果后再继续。"
                : loading
                  ? "正在读取客户端配置…"
                  : operationBusy || saving
                    ? "操作进行中，请等待结果。"
                    : editorOpen
                      ? "请先保存连接，再选择客户端和模型。"
                      : selectedRunNeedsAttention
                        ? "上次应用尚未全部成功，请处理操作结果或仅重试失败项。"
                        : readyToOpen
                          ? "配置已就绪，下一步：打开客户端。需要重启的客户端请先保存工作。"
                          : "选择要配置的客户端和模型，然后点击“检查并应用”。"}
            </p>
            {run && (
              <div className="mt-2.5 rounded-xl border border-slate-200 bg-slate-50 p-3 text-sm dark:border-slate-700 dark:bg-slate-800">
                <div className="flex flex-wrap items-center justify-between gap-2">
                  <strong>最近一次操作：{runStateText(run.state)}</strong>
                  {run.state === "running" ? (
                    <Button
                      size="sm"
                      variant="outline"
                      disabled={cancellingId === run.operationId}
                      onClick={() => void cancel()}
                    >
                      {cancellingId === run.operationId
                        ? "取消中…"
                        : "取消操作"}
                    </Button>
                  ) : (
                    run.items.some((item) => item.state === "failed") && (
                      <Button
                        size="sm"
                        disabled={
                          configurationBlocked || !retrySelections.length
                        }
                        onClick={() => void activate(true)}
                      >
                        仅重试失败项
                      </Button>
                    )
                  )}
                </div>
                {run.state === "running" &&
                  (polling.warning || polling.elapsed >= 5) && (
                    <div className="mt-2 flex flex-wrap items-center gap-2 text-xs">
                      <span>
                        已等待 {polling.elapsed} 秒。
                        {polling.warning || "正在确认应用结果。"}
                      </span>
                      <Button
                        variant="outline"
                        size="sm"
                        disabled={polling.reading}
                        onClick={polling.queryNow}
                      >
                        {polling.reading ? "查询中…" : "立即查询"}
                      </Button>
                    </div>
                  )}
                {run.state !== "running" &&
                  run.items.some((item) => item.state === "failed") && (
                    <p className="mt-1 break-words text-xs text-slate-500 dark:text-slate-300">
                      {retrySelections.length
                        ? "将按原配置重试：" +
                          retrySelections
                            .map(
                              (item) =>
                                label(item.appId) + " · " + item.modelId,
                            )
                            .join("、")
                        : run.connectionId !== connection?.id
                          ? "请切回原连接后重试失败项。"
                          : "原配置已变更或重试记录不可用，请重新检查并应用。"}
                    </p>
                  )}
                {run.items.length > 0 && (
                  <ul className="mt-2 space-y-1 text-xs">
                    {run.items.map((item) => (
                      <li key={item.appId}>
                        <b>{label(item.appId)}</b>：{itemStateText(item.state)}{" "}
                        · {item.message}
                      </li>
                    ))}
                  </ul>
                )}
              </div>
            )}
            <div className="mt-2.5 space-y-2">
              {clients.map((client) => {
                const app = apps.find((item) => item.id === client.appId)!;
                const rowValidation = validation[client.appId];
                const binding = bindingPresentation(
                  client,
                  connection,
                  status.connections,
                  modelDrafts[app.id],
                  fallbackPolicies[app.id],
                  loading || statusUncertain,
                );
                const applyOnOpen =
                  app.id === "codex" &&
                  binding.differs &&
                  Boolean(
                    modelDrafts.codex ||
                      fallbackPolicies.codex.enabled ||
                      (connection &&
                        client.connectionId === connection.id &&
                        client.modelId),
                  );
                const canQuickApplyOpenOther =
                  app.id !== "codex" &&
                  client.installed &&
                  binding.differs &&
                  Boolean(connection) &&
                  Boolean(modelDrafts[app.id].trim());
                const newSession =
                  (app.id === "claude" || app.id === "hermes") &&
                  client.state === "restart_required";
                const launchAction = newSession
                  ? "打开新会话"
                  : client.state === "restart_required"
                    ? "重启"
                    : "打开";
                const isCompactUninstalled =
                  !loading &&
                  !client.installed &&
                  client.appliedRevision == null &&
                  !client.message &&
                  !rowValidation &&
                  !enabled[app.id] &&
                  !modelDrafts[app.id] &&
                  !fallbackPolicies[app.id].enabled;
                const currentFallbacks = fallbackModelsFor(app.id);
                return (
                  <article
                    key={client.appId}
                    aria-label={`${app.label}客户端`}
                    data-selected={enabled[app.id]}
                    className={`workspace-client grid min-w-0 grid-cols-1 items-start gap-3 rounded-xl border border-slate-200 md:grid-cols-[155px_minmax(0,1fr)_195px] dark:border-slate-700 ${
                      isCompactUninstalled
                        ? "workspace-client-uninstalled items-center opacity-80"
                        : ""
                    }`}
                  >
                    <div className="min-w-0">
                      <label className="flex items-center gap-2 text-sm font-medium">
                        <input
                          type="checkbox"
                          checked={enabled[app.id]}
                          disabled={configurationBlocked || !connection}
                          onChange={(e) =>
                            setEnabled({
                              ...enabled,
                              [app.id]: e.target.checked,
                            })
                          }
                        />
                        <span
                          aria-hidden="true"
                          className={`workspace-client-icon workspace-client-icon-${app.id}`}
                        >
                          {app.id === "claude" ? (
                            <Code2 size={15} />
                          ) : app.id === "codex" ? (
                            <Command size={15} />
                          ) : app.id === "hermes" ? (
                            <Terminal size={15} />
                          ) : (
                            <Monitor size={15} />
                          )}
                        </span>
                        {app.label}
                      </label>
                      <p className="ml-5 mt-0.5 text-xs text-slate-500">
                        {loading ? "状态读取中" : stateText(client.state)}
                        {client.version ? ` · ${client.version}` : ""}
                      </p>
                    </div>
                    <div className="min-w-0">
                      <div
                        className={
                          isCompactUninstalled
                            ? "flex flex-wrap items-center gap-3"
                            : ""
                        }
                      >
                        <WorkspaceModelCombobox
                          id={`workspace-model-${app.id}`}
                          ariaLabel={`${app.label}模型`}
                          pickerAriaLabel={`选择${app.label}模型`}
                          datalistId={`workspace-models-${app.id}`}
                          models={models}
                          value={modelDrafts[app.id]}
                          placeholder={
                            isCompactUninstalled
                              ? "未检测到安装，也可预先填写模型 ID"
                              : "输入模型 ID，或点右侧展开选择"
                          }
                          disabled={configurationBlocked || !connection}
                          onChange={(value) => changeModel(app.id, value)}
                        />
                        <div
                          className={`workspace-fallback text-xs text-slate-500 ${
                            isCompactUninstalled ? "shrink-0" : "mt-1.5"
                          }`}
                        >
                          <label className="flex items-center gap-2">
                            <input
                              type="checkbox"
                              checked={fallbackPolicies[app.id].enabled}
                              disabled={configurationBlocked || !connection}
                              onChange={(e) =>
                                updateFallback(app.id, {
                                  enabled: e.target.checked,
                                })
                              }
                            />
                            启用模型降级
                          </label>
                        </div>
                      </div>
                      {fallbackPolicies[app.id].enabled && (
                        <div className="mt-2 space-y-2 border-l-2 border-blue-200 pl-3 text-xs text-slate-500 dark:border-blue-800">
                          <div className="flex items-center justify-between text-[11px] text-slate-500">
                            <span>主模型</span>
                            <span className="max-w-[70%] truncate font-mono text-slate-700 dark:text-slate-300">
                              {mainModelFor(app.id) || "请先填写上方模型"}
                            </span>
                          </div>
                          {Boolean(mainModelFor(app.id).trim()) &&
                            currentFallbacks.length === 0 && (
                              <p className="rounded bg-amber-50 px-2 py-1 text-[11px] text-amber-800 dark:bg-amber-950/60 dark:text-amber-200">
                                尚未添加备用模型，请点击下方「添加备用模型」填写后才会生效。
                              </p>
                            )}
                          <div className="space-y-1.5">
                            {currentFallbacks.map((model, index) => (
                              <div
                                key={index}
                                className="flex items-center gap-1.5"
                              >
                                <span className="w-5 shrink-0 text-center text-[11px] text-slate-400">
                                  {index + 2}
                                </span>
                                <WorkspaceModelCombobox
                                  compact
                                  ariaLabel={`${app.label}备用模型`}
                                  pickerAriaLabel={`选择${app.label}备用模型 ${index + 1}`}
                                  models={models}
                                  value={model}
                                  placeholder="输入备用模型 ID，或点右侧选择"
                                  disabled={configurationBlocked || !connection}
                                  onChange={(nextValue) => {
                                    const next = [...currentFallbacks];
                                    next[index] = nextValue;
                                    setFallbackModels(app.id, next);
                                  }}
                                />
                                {currentFallbacks.length > 1 && (
                                  <>
                                    <button
                                      type="button"
                                      aria-label={`上移备用模型 ${index + 1}`}
                                      title="提高此备用模型优先级"
                                      className="shrink-0 rounded p-0.5 text-slate-500 hover:bg-slate-100 disabled:opacity-40 dark:hover:bg-slate-800"
                                      disabled={
                                        configurationBlocked || index === 0
                                      }
                                      onClick={() =>
                                        moveFallback(app.id, index, index - 1)
                                      }
                                    >
                                      <ArrowUp aria-hidden="true" size={12} />
                                    </button>
                                    <button
                                      type="button"
                                      aria-label={`下移备用模型 ${index + 1}`}
                                      title="降低此备用模型优先级"
                                      className="shrink-0 rounded p-0.5 text-slate-500 hover:bg-slate-100 disabled:opacity-40 dark:hover:bg-slate-800"
                                      disabled={
                                        configurationBlocked ||
                                        index === currentFallbacks.length - 1
                                      }
                                      onClick={() =>
                                        moveFallback(app.id, index, index + 1)
                                      }
                                    >
                                      <ArrowDown aria-hidden="true" size={12} />
                                    </button>
                                  </>
                                )}
                                <button
                                  type="button"
                                  aria-label="删除备用模型"
                                  className="shrink-0 px-1 text-red-600"
                                  disabled={configurationBlocked}
                                  onClick={() =>
                                    setFallbackModels(
                                      app.id,
                                      currentFallbacks.filter(
                                        (_, i) => i !== index,
                                      ),
                                    )
                                  }
                                >
                                  ×
                                </button>
                              </div>
                            ))}
                          </div>
                          <button
                            type="button"
                            className="inline-flex items-center gap-1 rounded px-1.5 py-0.5 font-medium text-blue-600 hover:bg-blue-50 disabled:opacity-50 dark:text-blue-400 dark:hover:bg-blue-950/40"
                            disabled={
                              configurationBlocked ||
                              !mainModelFor(app.id).trim()
                            }
                            onClick={() => addFallback(app.id)}
                          >
                            <Plus aria-hidden="true" size={12} />
                            添加备用模型
                          </button>
                        </div>
                      )}
                      {binding.differs &&
                        Boolean(
                          enabled[app.id] ||
                            modelDrafts[app.id] ||
                            fallbackPolicies[app.id].enabled,
                        ) && (
                          <p className="mt-2 rounded bg-amber-50 p-2 text-xs font-medium text-amber-800 dark:bg-amber-950 dark:text-amber-200">
                            尚未应用：上方选择与客户端配置不同。
                            {!enabled[app.id] && "未选中，不会应用于批量操作。"}
                          </p>
                        )}
                      {rowValidation && (
                        <p
                          className={`mt-1 break-all text-xs ${rowValidation.valid ? "text-emerald-600" : "text-red-600"}`}
                        >
                          {rowValidation.valid ? "验证通过" : "验证未通过"}：
                          {rowValidation.message}
                          {!rowValidation.valid && connection && (
                            <span className="mt-1 block">
                              {protocolFailureHint(connection.protocol)}
                            </span>
                          )}
                        </p>
                      )}
                      {!isCompactUninstalled && (
                        <WorkspaceReliability
                          client={client}
                          uncertain={
                            loading || statusUncertain || operationBusy
                          }
                          onEdit={
                            !configurationBlocked &&
                            connection?.id === client.connectionId &&
                            connection?.revision === client.appliedRevision
                              ? () =>
                                  document
                                    .getElementById(`workspace-model-${app.id}`)
                                    ?.focus()
                              : undefined
                          }
                          onDiagnose={diagnose}
                        />
                      )}
                      {client.message && (
                        <p className="mt-1 break-all text-xs text-slate-500">
                          {client.message}
                        </p>
                      )}
                    </div>
                    <div className="flex flex-wrap justify-end gap-1">
                      {!isCompactUninstalled && (
                        <div
                          id={`binding-${app.id}`}
                          className="mb-1 w-full space-y-1 text-xs"
                        >
                          <p className="break-all font-medium">
                            {loading ? "正在读取已应用配置…" : binding.record}
                          </p>
                          <p className="text-slate-500">
                            {applyOnOpen
                              ? "点击后先应用此卡片的模型配置。若 Codex 正在运行，将询问是否重启。"
                              : binding.launchHint}
                          </p>
                        </div>
                      )}
                      {canQuickApplyOpenOther && (
                        <Button
                          variant="default"
                          size="sm"
                          onClick={() =>
                            void launch(app.id, selectionFor(app.id))
                          }
                          disabled={configurationBlocked || !client.installed}
                          aria-label={`应用当前模型并启动 ${app.label}`}
                        >
                          {launching === app.id
                            ? "处理中…"
                            : `应用并${newSession ? "新会话" : launchAction}`}
                        </Button>
                      )}
                      <Button
                        variant="outline"
                        size="sm"
                        onClick={() =>
                          void launch(
                            app.id,
                            applyOnOpen ? selectionFor(app.id) : undefined,
                          )
                        }
                        disabled={configurationBlocked || !client.installed}
                        aria-label={`${launchAction} ${app.label}`}
                        aria-describedby={
                          isCompactUninstalled ? undefined : `binding-${app.id}`
                        }
                      >
                        {launching === app.id && (
                          <Loader2
                            aria-hidden="true"
                            className="workspace-spinner h-3.5 w-3.5"
                          />
                        )}
                        {launching === app.id
                          ? newSession
                            ? "启动中…"
                            : `${launchAction}中…`
                          : applyOnOpen
                            ? `应用并${launchAction}`
                            : newSession
                              ? "新会话"
                              : launchAction}
                      </Button>
                      {app.id === "claude" &&
                        client.installed &&
                        Boolean(cliWorkspace) && (
                          <Button
                            variant="ghost"
                            size="sm"
                            title={cliWorkspace!}
                            disabled={configurationBlocked || !client.installed}
                            aria-label={`使用上次目录打开（${folderBasename(cliWorkspace!)}）`}
                            onClick={() =>
                              void launch("claude", undefined, cliWorkspace!)
                            }
                            className="h-7 px-2 text-[11px] text-blue-600 dark:text-blue-400"
                          >
                            <FolderOpen
                              aria-hidden="true"
                              className="h-3 w-3"
                            />
                            上次目录：{folderBasename(cliWorkspace!)}
                          </Button>
                        )}
                      {!isCompactUninstalled && (
                        <Button
                          variant="ghost"
                          size="sm"
                          disabled={
                            operationBusy ||
                            saving ||
                            statusUncertain ||
                            (client.appliedRevision == null &&
                              !client.actions.includes("restore"))
                          }
                          onClick={() => void restore(client)}
                        >
                          恢复之前配置
                        </Button>
                      )}
                    </div>
                  </article>
                );
              })}
            </div>
          </div>
        </section>
        <footer className="workspace-footer mt-auto shrink-0 text-sm text-slate-500">
          <section aria-label="工作台操作" className="workspace-action-bar">
            <span className="workspace-action-title">
              {statusUncertain
                ? "状态待确认"
                : loading
                  ? "正在读取"
                  : operationBusy || saving
                    ? "正在处理"
                    : editorOpen
                      ? "编辑连接"
                      : selectedRunNeedsAttention
                        ? "需要处理"
                        : readyToOpen
                          ? "配置就绪"
                          : "准备开始"}
              <small>
                {statusUncertain
                  ? "请重新读取状态后继续"
                  : loading || operationBusy || saving
                    ? "请等待操作结果"
                    : editorOpen
                      ? "保存或取消编辑后继续"
                      : selectedRunNeedsAttention
                        ? "请查看失败项并重试"
                        : readyToOpen
                          ? "下一步：打开客户端"
                          : "选择模型后，检查并应用配置"}
              </small>
            </span>
            <div className="workspace-actions flex flex-wrap gap-2">
              <Button
                variant="ghost"
                size="sm"
                onClick={() => void validate()}
                disabled={configurationBlocked || !connection}
              >
                仅验证
              </Button>
              <Button
                size="sm"
                variant={readyToOpen ? "outline" : "default"}
                onClick={() => void activate()}
                disabled={configurationBlocked || !connection}
              >
                {busy ? (
                  <Loader2
                    aria-hidden="true"
                    className="workspace-spinner h-4 w-4"
                  />
                ) : (
                  <Check aria-hidden="true" className="h-4 w-4" />
                )}
                {busy ? "处理中…" : "检查并应用"}
              </Button>
              {readyToOpen && (
                <Button size="sm" onClick={() => void openSelected()}>
                  打开客户端{" "}
                  <ArrowRight aria-hidden="true" className="h-4 w-4" />
                </Button>
              )}
            </div>
          </section>
          <p className="workspace-action-note" role="note">
            检查并应用会验证模型和实际路由，使用少量公司额度；无需先单独验证。完成后由你打开客户端，确认真实任务效果。
          </p>

          <div className="workspace-utilities">
            {!readyToOpen ? (
              <Button
                variant="ghost"
                size="sm"
                title="沿用已应用配置打开，不会应用当前模型草稿"
                disabled={
                  configurationBlocked ||
                  !clients.some((c) => enabled[c.appId] && isLaunchable(c))
                }
                onClick={() => void openSelected()}
              >
                打开所选已配置应用
              </Button>
            ) : (
              <span className="text-emerald-600 dark:text-emerald-400">
                当前草稿与已生效配置一致
              </span>
            )}

            <span>
              {loading
                ? "正在读取工作台…"
                : connection
                  ? `已选连接：${connection.name} · 修订 ${connection.revision}`
                  : "请选择或新建连接"}
            </span>
            <div className="flex items-center gap-3">
              <Button
                variant="ghost"
                size="sm"
                onClick={() => {
                  if (diagnostic) {
                    setDiagnostic(null);
                  } else {
                    void diagnose();
                  }
                }}
                aria-expanded={Boolean(diagnostic)}
                aria-controls="workspace-diagnostics"
              >
                {diagnostic ? "关闭诊断" : "诊断"}
              </Button>
            </div>
          </div>
        </footer>
        {diagnostic && (
          <section
            ref={diagnosticPanel}
            tabIndex={-1}
            id="workspace-diagnostics"
            role="dialog"
            aria-label="工作台诊断信息"
            onKeyDown={(e) => {
              if (e.key === "Escape") {
                e.preventDefault();
                setDiagnostic(null);
              }
            }}
            className="fixed inset-x-4 bottom-16 z-40 mx-auto max-h-64 max-w-3xl overflow-auto rounded-2xl border border-slate-300 bg-white p-4 text-xs text-slate-700 shadow-2xl dark:border-slate-700 dark:bg-slate-900 dark:text-slate-200"
          >
            <div className="mb-2 flex flex-wrap items-center justify-between gap-2">
              <strong>诊断信息（已脱敏）</strong>
              <div className="flex items-center gap-1.5">
                <Button
                  type="button"
                  variant="outline"
                  size="sm"
                  aria-label="复制诊断信息"
                  onClick={() => void copyDiagnostic()}
                  className="gap-1"
                >
                  <Copy aria-hidden="true" className="h-3.5 w-3.5" />
                  {copiedDiagnostic ? "已复制" : "复制"}
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() => void settingsApi.openAppConfigFolder()}
                  className="gap-1"
                >
                  <FolderOpen aria-hidden="true" className="h-3.5 w-3.5" />
                  打开配置目录
                </Button>
                <Button
                  type="button"
                  variant="ghost"
                  size="sm"
                  onClick={() => setDiagnostic(null)}
                >
                  关闭
                </Button>
              </div>
            </div>
            <pre className="whitespace-pre-wrap break-all rounded-lg bg-slate-100 p-2.5 font-mono dark:bg-slate-950">
              {diagnostic}
            </pre>
          </section>
        )}
      </div>
    </main>
  );
}
function label(id: string) {
  return apps.find((app) => app.id === id)?.label ?? id;
}
function isDesktop(id: WorkspaceAppId) {
  return id === "codex" || id === "claude-desktop";
}
function confirmRestart(ids: WorkspaceAppId[], applied = false) {
  const names = ids.map(label).join("、");
  return ask(
    `${applied ? "模型配置已应用。" : ""}请先保存 ${names} 中的工作，现在重启以加载配置吗？`,
    { title: `重启 ${names}`, okLabel: "立即重启", cancelLabel: "稍后" },
  );
}
// The backend can flag a repair before all selected clients have been processed.
function journalProgress(
  next: ActivationRun,
  selections: WorkspaceSelection[],
): ActivationRun {
  if (
    next.state === "needs_recovery" &&
    selections.some((s) => !next.items.some((item) => item.appId === s.appId))
  ) {
    return { ...next, state: "running" };
  }
  return next;
}
function activationFeedback(next: ActivationRun) {
  if (next.state === "cancelled") return "操作已取消；已完成项目不会自动恢复。";
  if (next.state === "running") return "正在应用配置并检查实际路由…";
  return next.state === "completed" &&
    next.items.length > 0 &&
    next.items.every((item) => item.state === "succeeded")
    ? "配置已应用；请按需手动打开客户端。"
    : "操作完成，部分客户端需要处理。";
}
function isLaunchable(client: WorkspaceClientStatus) {
  return client.state === "configured" || client.state === "restart_required";
}
function runStateText(state: ActivationRun["state"]) {
  return {
    running: "进行中",
    completed: "已完成",
    cancelled: "已取消",
    needs_recovery: "需要恢复",
  }[state];
}
function itemStateText(state: ActivationRun["items"][number]["state"]) {
  return {
    succeeded: "成功",
    failed: "失败",
    cancelled: "已取消",
  }[state];
}
function stateText(state: WorkspaceClientStatus["state"]) {
  return {
    not_configured: "未配置",
    configured: "已配置",
    restart_required: "需要重启",
    needs_repair: "需要修复",
    not_installed: "未安装",
  }[state];
}
export default BusinessWorkspace;
