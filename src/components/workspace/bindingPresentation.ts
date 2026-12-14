import type {
  ConnectionSummary,
  ModelFallbackPolicy,
  WorkspaceClientStatus,
} from "@/lib/api/workspace";

// Disabled policies have no effect, even if the editor retains backup drafts.
const policyKey = (policy?: ModelFallbackPolicy | null) =>
  JSON.stringify(
    policy?.enabled
      ? policy.chains
          .map((chain) => ({
            primaryModel: chain.primaryModel,
            fallbackModels: chain.fallbackModels ?? [],
          }))
          .sort((a, b) => a.primaryModel.localeCompare(b.primaryModel))
      : null,
  );

export function bindingPresentation(
  client: WorkspaceClientStatus,
  connection: ConnectionSummary | undefined,
  connections: ConnectionSummary[],
  model: string,
  policy: ModelFallbackPolicy,
  uncertain: boolean,
) {
  const recorded = client.appliedRevision != null;
  const confirmed =
    !uncertain &&
    recorded &&
    Boolean(client.connectionId) &&
    Boolean(client.modelId) &&
    (client.state === "configured" || client.state === "restart_required");
  const differs =
    Boolean(connection) &&
    (!recorded ||
      client.connectionId !== connection?.id ||
      client.appliedRevision !== connection?.revision ||
      client.modelId !== model ||
      policyKey(client.modelFallbackPolicy) !== policyKey(policy));
  const name =
    connections.find((c) => c.id === client.connectionId)?.name ??
    client.connectionId ??
    "未知连接";
  const detail = `${name} · v${client.appliedRevision} · 主模型 ${client.modelId ?? "未知"}`;
  const record = recorded
    ? `${confirmed ? "已应用配置" : "上次记录（待确认）"}：${detail}`
    : "尚无已应用配置记录";
  const launchHint = confirmed
    ? client.state === "restart_required"
      ? client.appId === "claude" || client.appId === "hermes"
        ? "新会话将加载已应用配置；现有会话保持原配置。"
        : "重启后加载已应用配置；请先保存未完成工作。"
      : "打开将使用已应用配置，不会应用上方修改。"
    : "请先确认客户端配置状态。";
  return { record, differs: !uncertain && differs, launchHint };
}
