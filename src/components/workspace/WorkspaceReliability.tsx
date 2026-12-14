import { useEffect, useState } from "react";
import { RefreshCw, ShieldCheck } from "lucide-react";
import { Button } from "@/components/ui/button";
import { workspaceApi, type WorkspaceClientStatus } from "@/lib/api/workspace";

import { WorkspaceRouteEvents } from "./WorkspaceRouteEvents";

type Snapshot = Awaited<ReturnType<typeof workspaceApi.reliability>>;

/** Routing evidence belongs to the applied binding, never to the model draft. */
interface ReliabilityProps {
  client: WorkspaceClientStatus;
  uncertain?: boolean;
  onEdit?: () => void;
  onDiagnose?: () => void;
}

export function WorkspaceReliability(props: ReliabilityProps) {
  const { appId, connectionId, appliedRevision, restoreOperationId } =
    props.client;
  const scope = JSON.stringify([
    appId,
    connectionId,
    appliedRevision,
    restoreOperationId,
  ]);
  return <BindingReliability key={scope} {...props} />;
}

function BindingReliability({
  client,
  uncertain = false,
  onEdit,
  onDiagnose,
}: ReliabilityProps) {
  const { appId, connectionId, appliedRevision, restoreOperationId } = client;
  const [result, setResult] = useState<Snapshot | null>(null);
  const [failed, setFailed] = useState(false);
  const [reading, setReading] = useState(false);
  const [refresh, setRefresh] = useState(0);
  const configured = Boolean(connectionId) && appliedRevision != null;
  const records = result?.records ?? [];
  const events = result?.events;
  const hasHistory = Boolean(events?.length || records.length);

  useEffect(() => {
    if (!configured) return;
    let disposed = false;
    let pending = false;
    const read = async () => {
      if (pending) return;
      pending = true;
      setReading(true);
      try {
        const data = await workspaceApi.reliability(
          appId,
          connectionId!,
          appliedRevision!,
          restoreOperationId ?? null,
        );
        if (!disposed) {
          setResult(data);
          setFailed(false);
        }
      } catch {
        if (!disposed) setFailed(true);
      } finally {
        pending = false;
        if (!disposed) setReading(false);
      }
    };
    void read();
    const timer = window.setInterval(() => {
      if (document.visibilityState !== "hidden") void read();
    }, 15000);
    return () => {
      disposed = true;
      window.clearInterval(timer);
    };
  }, [
    appId,
    connectionId,
    appliedRevision,
    configured,
    restoreOperationId,
    refresh,
  ]);

  if (!configured)
    return (
      <p className="mt-2 text-xs text-slate-500">应用配置后查看自动备用状态</p>
    );
  const bindingUncertain =
    uncertain ||
    (client.state !== "configured" && client.state !== "restart_required");
  const latest = records[0];
  const chain = client.modelFallbackPolicy?.chains.find(
    (item) => item.primaryModel.trim() === client.modelId?.trim(),
  );
  const protectedByFallback = Boolean(
    client.modelFallbackPolicy?.enabled && chain?.fallbackModels?.length,
  );
  return (
    <section
      className="workspace-reliability mt-2 rounded-lg border border-slate-200 bg-slate-50 px-2.5 py-2 text-xs dark:border-slate-700 dark:bg-slate-800"
      aria-label="自动备用与路由记录"
    >
      <div className="flex items-center justify-between gap-2">
        <span className="flex items-center gap-1.5 font-medium">
          <ShieldCheck aria-hidden="true" size={14} />
          {bindingUncertain
            ? "上次备用配置（待确认）"
            : protectedByFallback
              ? "自动备用已开启"
              : "自动备用未开启"}
        </span>
        <Button
          variant="ghost"
          size="sm"
          aria-label="刷新路由记录"
          disabled={reading}
          onClick={() => setRefresh((value) => value + 1)}
        >
          <RefreshCw
            aria-hidden="true"
            size={13}
            className={reading ? "workspace-spinner" : ""}
          />
        </Button>
      </div>
      {protectedByFallback && (
        <p className="mt-1 break-words text-slate-500">
          {bindingUncertain ? "上次记录顺序：" : "已应用顺序："}
          {[client.modelId, ...chain!.fallbackModels!].join(" → ")}
        </p>
      )}
      {failed && (
        <p role="status" className="mt-2 text-amber-700 dark:text-amber-300">
          {hasHistory
            ? "路由记录读取失败；下方为上次读取结果"
            : result
              ? "路由记录读取失败；上次读取时暂无路由记录"
              : "路由记录读取失败"}
        </p>
      )}
      {bindingUncertain && hasHistory ? (
        <p className="mt-2 text-amber-700 dark:text-amber-300">
          绑定待确认，下方为上次绑定的记录
        </p>
      ) : null}
      {events?.length ? (
        <WorkspaceRouteEvents
          events={events}
          uncertain={bindingUncertain}
          onEdit={onEdit}
          onDiagnose={onDiagnose}
        />
      ) : !events && latest ? (
        <p className="mt-2 break-words font-medium">
          最近响应来自{latest.kind === "fallback" ? "备用" : "主"}模型：
          {latest.toModel}
        </p>
      ) : (
        !failed && (
          <p className="mt-2 text-slate-500">
            {reading ? "正在读取路由记录…" : "暂无路由记录"}
          </p>
        )
      )}
      {!events && records.length > 0 && (
        <details className="mt-2">
          <summary className="cursor-pointer text-blue-700 dark:text-blue-300">
            最近路由记录（{records.length}）
          </summary>
          <ol className="mt-2 space-y-3" aria-label="最近路由记录">
            {records.map((record) => (
              <li
                key={record.id}
                className="border-l-2 border-slate-300 pl-2 dark:border-slate-600"
              >
                <p className="break-words font-medium">
                  {record.kind === "fallback"
                    ? `${record.fromModel ?? "优先模型"} → ${record.toModel}`
                    : record.toModel}
                </p>
                <p className="mt-1 text-slate-500">
                  {record.kind === "fallback"
                    ? "优先路由不可用或暂缓，已选择备用模型"
                    : "主模型已返回响应"}
                </p>
                <time className="text-slate-500" dateTime={record.occurredAt}>
                  {new Date(record.occurredAt).toLocaleString()}
                </time>
              </li>
            ))}
          </ol>
          <p className="mt-2 text-[11px] leading-relaxed text-slate-500">
            仅记录本次 CC Switch
            运行期间、当前已应用配置的响应。收到响应不代表完整任务成功，也不代表其他并发请求使用同一模型。
          </p>
        </details>
      )}
    </section>
  );
}
