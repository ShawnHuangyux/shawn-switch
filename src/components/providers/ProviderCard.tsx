import { useMemo } from "react";
import { AlertTriangle, GripVertical } from "lucide-react";
import { useTranslation } from "react-i18next";
import { useQuery } from "@tanstack/react-query";
import type {
  DraggableAttributes,
  DraggableSyntheticListeners,
} from "@dnd-kit/core";
import type { Provider } from "@/types";
import type { AppId } from "@/lib/api";
import { authApi } from "@/lib/api";
import { cn } from "@/lib/utils";
import { ProviderActions } from "@/components/providers/ProviderActions";
import { ProviderIcon } from "@/components/ProviderIcon";
import { ProviderHealthBadge } from "@/components/providers/ProviderHealthBadge";
import { FailoverPriorityBadge } from "@/components/providers/FailoverPriorityBadge";
import { extractCodexBaseUrl } from "@/utils/providerConfigUtils";
import { resolveManagedAccountId } from "@/lib/authBinding";
import {
  resolveCodexOfficialIdentity,
  supportsOfficialProxyTakeover,
  providerNeedsRouting,
} from "@/utils/providerCapabilities";
import { useProviderHealth } from "@/lib/query/failover";
import { ProviderStatusBadge } from "@/components/providers/ProviderStatusBadge";
import { ModelFallbackHealth } from "@/components/providers/ModelFallbackHealth";
import {
  providerMissesLadder,
  resolveProviderOutboundModels,
} from "@/components/providers/forms/modelFallbackHelpers";
import { isProxyAppId } from "@/config/appConfig";
import { useAppProxyConfig } from "@/lib/query/proxy";

interface DragHandleProps {
  attributes: DraggableAttributes;
  listeners: DraggableSyntheticListeners;
  isDragging: boolean;
}

interface ProviderCardProps {
  provider: Provider;
  isCurrent: boolean;
  appId: AppId;
  onSwitch: (provider: Provider) => void;
  onEdit: (provider: Provider) => void;
  onDelete: (provider: Provider) => void;
  onOpenWebsite: (url: string) => void;
  onDuplicate: (provider: Provider) => void;
  onTest?: (provider: Provider) => void;
  isTesting?: boolean;
  isProxyRunning: boolean;
  isProxyTakeover?: boolean; // 代理接管模式（Live配置已被接管，切换为热切换）
  dragHandleProps?: DragHandleProps;
  isAutoFailoverEnabled?: boolean; // 是否开启自动故障转移
  failoverPriority?: number; // 故障转移优先级（1 = P1, 2 = P2, ...）
  isInFailoverQueue?: boolean; // 是否在故障转移队列中
  onToggleFailover?: (enabled: boolean) => void; // 切换故障转移队列
  activeProviderId?: string; // 代理当前实际使用的供应商 ID（用于故障转移模式下标注绿色边框）
}

const extractApiUrl = (provider: Provider, fallbackText: string) => {
  if (provider.notes?.trim()) {
    return provider.notes.trim();
  }

  if (provider.websiteUrl) {
    return provider.websiteUrl;
  }

  const config = provider.settingsConfig;

  if (config && typeof config === "object") {
    const object = config as Record<string, any>;
    const envBase = object?.env?.ANTHROPIC_BASE_URL;
    if (typeof envBase === "string" && envBase.trim()) {
      return envBase;
    }

    const directBaseUrl =
      object.baseUrl ||
      object.base_url ||
      object.options?.baseURL ||
      (Array.isArray(object.models)
        ? object.models.find(
            (model: unknown) =>
              model &&
              typeof model === "object" &&
              typeof (model as Record<string, unknown>).baseUrl === "string",
          )?.baseUrl
        : undefined);
    if (typeof directBaseUrl === "string" && directBaseUrl.trim()) {
      return directBaseUrl;
    }

    const baseUrl = object.config;

    if (typeof baseUrl === "string" && baseUrl.includes("base_url")) {
      const extractedBaseUrl = extractCodexBaseUrl(baseUrl);
      if (extractedBaseUrl) {
        return extractedBaseUrl;
      }
    }
  }

  return fallbackText;
};

export function ProviderCard({
  provider,
  isCurrent,
  appId,
  onSwitch,
  onEdit,
  onDelete,
  onOpenWebsite,
  onDuplicate,
  onTest,
  isTesting,
  isProxyRunning,
  isProxyTakeover = false,
  dragHandleProps,
  isAutoFailoverEnabled = false,
  failoverPriority,
  isInFailoverQueue = false,
  onToggleFailover,
  activeProviderId,
}: ProviderCardProps) {
  const { t } = useTranslation();
  const codexOfficialIdentity = resolveCodexOfficialIdentity(appId, provider);
  const managedCodexAccountId = resolveManagedAccountId(
    provider.meta,
    "codex_oauth",
  )?.trim();
  const {
    data: codexAuthStatus,
    isSuccess: isCodexAuthStatusSuccess,
    isError: isCodexAuthStatusError,
  } = useQuery({
    queryKey: ["managed-auth-status", "codex_oauth"],
    queryFn: () => authApi.authGetStatus("codex_oauth"),
    enabled:
      codexOfficialIdentity === "managed_account" &&
      Boolean(managedCodexAccountId),
    staleTime: 30_000,
  });
  const managedCodexAccount = codexAuthStatus?.accounts.find(
    (account) => account.id === managedCodexAccountId,
  );
  const manualNote = provider.notes?.trim() || undefined;
  const providerNameIncludesAccountLogin = Boolean(
    managedCodexAccount?.login &&
      (provider.name.trim() === managedCodexAccount.login ||
        provider.name.trim() ===
          `OpenAI Official (${managedCodexAccount.login})`),
  );

  const { data: health } = useProviderHealth(
    provider.id,
    appId,
    isProxyAppId(appId),
  );

  const fallbackUrlText = t("provider.notConfigured", {
    defaultValue: "未配置接口地址",
  });

  const displayUrl = useMemo(() => {
    return extractApiUrl(provider, fallbackUrlText);
  }, [provider, fallbackUrlText]);

  const isClickableUrl = useMemo(() => {
    if (provider.notes?.trim()) {
      return false;
    }
    if (displayUrl === fallbackUrlText) {
      return false;
    }
    return true;
  }, [provider.notes, displayUrl, fallbackUrlText]);

  // 官方判定只认显式 category === "official"（SSOT），不回退 isOfficial 的空字段启发式。
  // 理由（此判定曾在「纯 category ↔ category+isOfficial 回退」间反复，结论钉死于此）：
  //  1) 封号保护是高代价决策，不该建立在「base_url/key 缺失」这种脆弱信号上——它无法区分
  //     「想直连官方」与「自定义但还没填完」，两者都表现为字段为空，必然误伤后者。
  //  2) 启发式在 UI 多拦的部分，执行层 useProviderActions.ts 也只认 category === "official"、
  //     并不兑现（绕过 UI 即可切换）→ 属虚保护，却以误伤 category 缺失的自定义供应商为代价。
  //  3) 预设导入的官方一定带 category="official"，category 缺失的「真官方」现实中≈不存在。
  // 真官方就该有显式 category；手动新建官方应引导标注，而不是靠空字段猜。
  const supportsOfficialRouting = supportsOfficialProxyTakeover(
    appId,
    provider,
  );
  const isOfficialBlockedByProxy =
    isProxyTakeover &&
    provider.category === "official" &&
    !supportsOfficialRouting;
  // 统一权威谓词（详见 providerNeedsRouting）：以 providerType 为准，不受
  // apiFormat 被改动/缺省影响。此 badge 仅在 Codex 视图渲染，故加 appId 守卫。
  const codexNeedsRouting =
    appId === "codex" && providerNeedsRouting(appId, provider);
  // 降级链是 app 级全局阶梯；这张卡只在该供应商参与降级时展示其模型健康度。
  const { data: proxyConfig } = useAppProxyConfig(
    isProxyAppId(appId) ? appId : "",
  );
  const ladder = proxyConfig?.modelFallbackLadder;
  const outboundModels = useMemo(
    () =>
      resolveProviderOutboundModels(
        appId,
        provider.settingsConfig as Record<string, unknown> | undefined,
      ),
    [appId, provider.settingsConfig],
  );
  const modelFallbackModels = useMemo(() => {
    if (!provider.meta?.modelFallbackEnabled || !ladder?.enabled) return [];
    return [
      ...new Set(
        // 出站模型排在最前：它才是实际在跑的那个，阶梯里的模型只有降级后才会
        // 被用到。漏掉它就会出现"一屏绿灯，底下连续失败"。
        [
          ...outboundModels,
          ...(ladder.chains ?? []).flatMap((chain) => [
            chain.primaryModel,
            ...(chain.fallbackModels ?? []),
          ]),
        ]
          .map((model) => model.trim())
          .filter((model): model is string => Boolean(model)),
      ),
    ];
  }, [provider.meta?.modelFallbackEnabled, ladder, outboundModels]);
  const missesLadder =
    Boolean(provider.meta?.modelFallbackEnabled) &&
    providerMissesLadder(outboundModels, ladder);

  const handleOpenWebsite = () => {
    if (!isClickableUrl) {
      return;
    }
    onOpenWebsite(displayUrl);
  };

  // 判断是否是"当前使用中"的供应商
  // - 故障转移模式：代理实际使用的供应商（activeProviderId）
  // - 普通模式：isCurrent
  const isActiveProvider = isAutoFailoverEnabled
    ? activeProviderId === provider.id
    : isCurrent;

  const shouldUseGreen = isProxyTakeover && isActiveProvider;
  const shouldUseBlue = !isProxyTakeover && isActiveProvider;
  const hasStateHighlight = shouldUseGreen || shouldUseBlue;

  return (
    <div
      className={cn(
        "relative overflow-hidden rounded-xl border border-border p-4 transition-all duration-300",
        "bg-card text-card-foreground group",
        isAutoFailoverEnabled || isProxyTakeover
          ? "hover:border-emerald-500/50"
          : "hover:border-border-active",
        shouldUseGreen &&
          "border-emerald-500/60 shadow-sm shadow-emerald-500/10",
        shouldUseBlue && "border-blue-500/60 shadow-sm shadow-blue-500/10",
        !hasStateHighlight && "hover:shadow-sm",
        dragHandleProps?.isDragging &&
          "cursor-grabbing border-primary shadow-lg scale-105 z-10",
      )}
    >
      <div
        className={cn(
          "absolute inset-0 bg-gradient-to-r to-transparent transition-opacity duration-500 pointer-events-none",
          shouldUseGreen && "from-emerald-500/10",
          shouldUseBlue && "from-blue-500/10",
          !hasStateHighlight && "from-primary/10",
          hasStateHighlight ? "opacity-100" : "opacity-0",
        )}
      />
      <div className="relative flex flex-col gap-4 sm:flex-row sm:items-center sm:justify-between">
        <div className="flex min-w-0 flex-1 items-center gap-2">
          {dragHandleProps && (
            <button
              type="button"
              className={cn(
                "-ml-1.5 flex-shrink-0 cursor-grab active:cursor-grabbing p-1.5",
                "text-muted-foreground/50 hover:text-muted-foreground transition-colors",
                dragHandleProps.isDragging && "cursor-grabbing",
              )}
              aria-label={t("provider.dragHandle")}
              {...dragHandleProps.attributes}
              {...dragHandleProps.listeners}
            >
              <GripVertical className="h-4 w-4" />
            </button>
          )}

          <div className="h-8 w-8 flex-shrink-0 rounded-lg bg-muted flex items-center justify-center border border-border group-hover:scale-105 transition-transform duration-300">
            <ProviderIcon
              icon={provider.icon?.trim() || undefined}
              name={provider.name}
              color={provider.iconColor}
              size={20}
            />
          </div>

          <div className="min-w-0 flex-1 space-y-1">
            <div className="flex flex-wrap items-center gap-2 min-h-7">
              <h3
                className={cn(
                  "text-base font-semibold leading-none",
                  codexOfficialIdentity && "min-w-0 flex-1 truncate",
                )}
                title={codexOfficialIdentity ? provider.name : undefined}
              >
                {provider.name}
              </h3>

              {appId === "claude-desktop" &&
                providerNeedsRouting(appId, provider) && (
                  <ProviderStatusBadge
                    tone="info"
                    label={t("provider.needsRouting", {
                      defaultValue: "需要路由",
                    })}
                  />
                )}

              {appId === "claude" && providerNeedsRouting(appId, provider) && (
                <ProviderStatusBadge
                  tone="info"
                  label={t("provider.needsRouting", {
                    defaultValue: "需要路由",
                  })}
                />
              )}

              {codexNeedsRouting && (
                <ProviderStatusBadge
                  tone="info"
                  label={t("provider.needsRouting", {
                    defaultValue: "需要路由",
                  })}
                />
              )}

              {appId === "claude" && provider.category === "official" && (
                <ProviderStatusBadge
                  label={t("provider.noRoutingSupport", {
                    defaultValue: "不支持路由",
                  })}
                />
              )}

              {isProxyRunning &&
                !supportsOfficialRouting &&
                isInFailoverQueue &&
                health && (
                  <ProviderHealthBadge
                    consecutiveFailures={health.consecutive_failures}
                    isHealthy={health.is_healthy}
                  />
                )}

              {isAutoFailoverEnabled &&
                !supportsOfficialRouting &&
                isInFailoverQueue &&
                failoverPriority && (
                  <FailoverPriorityBadge priority={failoverPriority} />
                )}
            </div>

            {codexOfficialIdentity && codexOfficialIdentity !== "api_key" ? (
              <div className="flex min-w-0 items-center gap-2 text-sm text-muted-foreground">
                {codexOfficialIdentity === "native_login" ? (
                  <span className="min-w-0 truncate" title={manualNote}>
                    {manualNote ??
                      t("codex.followCodexLoginDescription", {
                        defaultValue: "账号会随 Codex CLI 当前登录变化",
                      })}
                  </span>
                ) : managedCodexAccount ? (
                  <>
                    <span
                      className="min-w-0 truncate"
                      title={manualNote ?? managedCodexAccount.login}
                    >
                      {manualNote ??
                        (providerNameIncludesAccountLogin
                          ? t("codex.openAiAccount", {
                              defaultValue: "OpenAI 账号",
                            })
                          : managedCodexAccount.login)}
                    </span>
                    {managedCodexAccount.reauth_required && (
                      <span className="inline-flex shrink-0 items-center gap-1 text-amber-700 dark:text-amber-300">
                        <AlertTriangle className="h-3.5 w-3.5" />
                        {t("codexOauth.reauthBadge", "需要重新登录")}
                      </span>
                    )}
                  </>
                ) : isCodexAuthStatusError ? (
                  <span className="inline-flex min-w-0 items-center gap-1 text-amber-700 dark:text-amber-300">
                    <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                    <span className="truncate">
                      {t("codex.accountStatusUnavailable", {
                        defaultValue: "无法读取账号信息",
                      })}
                    </span>
                  </span>
                ) : isCodexAuthStatusSuccess ? (
                  <>
                    <span className="inline-flex min-w-0 items-center gap-1 text-sm text-amber-700 dark:text-amber-300">
                      <AlertTriangle className="h-3.5 w-3.5 shrink-0" />
                      <span className="truncate">
                        {t("codex.boundAccountUnavailable", {
                          defaultValue: "绑定的账号不可用",
                        })}
                      </span>
                    </span>
                    <button
                      type="button"
                      className="shrink-0 text-sm font-medium text-primary hover:underline"
                      onClick={() => onEdit(provider)}
                    >
                      {t("codex.chooseAccount", {
                        defaultValue: "选择账号",
                      })}
                    </button>
                  </>
                ) : (
                  <span className="min-w-0 truncate">
                    {t("codex.accountLoading", {
                      defaultValue: "正在加载账号…",
                    })}
                  </span>
                )}
              </div>
            ) : displayUrl ? (
              <button
                type="button"
                onClick={handleOpenWebsite}
                className={cn(
                  "inline-flex max-w-full items-center overflow-hidden text-left text-sm",
                  isClickableUrl
                    ? "text-blue-500 transition-colors hover:underline dark:text-blue-400 cursor-pointer"
                    : "text-muted-foreground cursor-default",
                )}
                title={displayUrl}
                disabled={!isClickableUrl}
              >
                <span className="min-w-0 truncate">{displayUrl}</span>
              </button>
            ) : null}
          </div>
        </div>

        <div className="flex items-center ml-auto min-w-0 gap-3">
          <div className="flex items-center gap-1.5 flex-shrink-0 opacity-0 pointer-events-none group-hover:opacity-100 group-focus-within:opacity-100 group-hover:pointer-events-auto group-focus-within:pointer-events-auto transition-opacity duration-200">
            <ProviderActions
              isCurrent={isCurrent}
              isTesting={isTesting}
              isProxyTakeover={isProxyTakeover}
              isOfficialBlockedByProxy={isOfficialBlockedByProxy}
              onSwitch={() => onSwitch(provider)}
              onEdit={() => onEdit(provider)}
              onDuplicate={() => onDuplicate(provider)}
              onTest={
                // 连通检测对第三方/自定义/Copilot/Codex-OAuth 供应商开放（这些正是旧的
                // 真实请求探测会误报、而可达性探测能正确处理的对象）。官方供应商
                // (category === "official") 一律隐藏：它们 base_url 故意留空、走客户端
                // 默认/OAuth 端点，cc-switch 没有可靠的探测目标（尤其 Claude Desktop
                // 官方是原生 1P 模式，根本不在请求路径上）。
                onTest && provider.category !== "official"
                  ? () => onTest(provider)
                  : undefined
              }
              onDelete={() => onDelete(provider)}
              isAutoFailoverEnabled={isAutoFailoverEnabled}
              isInFailoverQueue={isInFailoverQueue}
              onToggleFailover={
                supportsOfficialRouting ? undefined : onToggleFailover
              }
            />
          </div>
        </div>
      </div>

      {modelFallbackModels.length > 0 && isProxyAppId(appId) && (
        <ModelFallbackHealth
          providerId={provider.id}
          appType={appId}
          models={modelFallbackModels}
          mismatchModels={missesLadder ? outboundModels : []}
        />
      )}
    </div>
  );
}
