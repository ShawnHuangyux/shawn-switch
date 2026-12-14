import { useState } from "react";
import { AlertTriangle } from "lucide-react";
import { Button } from "@/components/ui/button";
import type { RouteEvent, RouteRequest } from "@/lib/api/workspace";
import {
  causeText,
  failurePresentation,
  requestText,
  stepText,
  transitionText,
} from "./routeEventPresentation";

function EventTime({ value }: { value: string }) {
  return <time dateTime={value}>{new Date(value).toLocaleString()}</time>;
}

function RequestDetails({ event }: { event: RouteRequest }) {
  return (
    <>
      <p className="font-medium">{requestText(event)}</p>
      {event.result === "fallback_response" && event.primaryModel && (
        <p>
          {event.primaryModel} → {event.responseModel}
        </p>
      )}
      {event.cause && event.result !== "cancelled" && (
        <p>优先路由：{causeText(event.cause)}</p>
      )}
      {event.result === "no_response" && (
        <p>{failurePresentation(event, false).reason}</p>
      )}
      <p>
        已发送 {event.sent} 次，跳过 {event.skipped} 次
      </p>
      {event.steps.length > 0 && (
        <ol className="ml-4 list-decimal">
          {event.steps.map((step, index) => (
            <li key={index}>{stepText(step)}</li>
          ))}
        </ol>
      )}
      {event.omitted > 0 && <p>另有 {event.omitted} 条明细已省略</p>}
    </>
  );
}

export function WorkspaceRouteEvents({
  events,
  uncertain,
  onEdit,
  onDiagnose,
}: {
  events: RouteEvent[];
  uncertain: boolean;
  onEdit?: () => void;
  onDiagnose?: () => void;
}) {
  const [expanded, setExpanded] = useState(false);
  // IPC orders by insertion at completion, not by request creation or wall clock.
  const request = events.find((event) => event.type === "request");
  const transition = events.find((event) => event.type === "transition");
  const failure =
    !uncertain && request?.result === "no_response"
      ? failurePresentation(request, Boolean(onEdit))
      : null;
  return (
    <div className="mt-2 min-w-0 space-y-1.5 [overflow-wrap:anywhere]">
      <p className="font-medium">
        {failure && (
          <AlertTriangle
            aria-hidden="true"
            className="mr-1 inline text-amber-700 dark:text-amber-300"
            size={14}
          />
        )}
        {request
          ? requestText(request, uncertain ? "上次绑定的请求" : "最近请求")
          : "暂无请求记录"}
      </p>
      {failure && (
        <div className="space-y-1">
          <p>{failure.reason}</p>
          {failure.action === "retry_later" ? (
            <p>稍后在原客户端重试</p>
          ) : (
            <Button
              type="button"
              variant="outline"
              size="sm"
              onClick={failure.action === "edit" ? onEdit : onDiagnose}
            >
              {failure.action === "edit" ? "查看模型配置" : "打开诊断"}
            </Button>
          )}
        </div>
      )}
      {transition && (
        <p className="text-slate-600 dark:text-slate-300">
          {uncertain ? "上次绑定的状态变化" : "最近状态变化"} ·{" "}
          {transitionText(transition)} ·{" "}
          <EventTime value={transition.occurredAt} />
        </p>
      )}
      <details onToggle={(e) => setExpanded(e.currentTarget.open)}>
        <summary className="cursor-pointer text-blue-700 dark:text-blue-300">
          查看路由详情
        </summary>
        {expanded && (
          <ol className="mt-2 space-y-2" aria-label="路由时间线">
            {events.map((event) => (
              <li
                key={event.id}
                className="space-y-0.5 border-l-2 border-slate-300 pl-2 dark:border-slate-600"
              >
                <span className="text-slate-600 dark:text-slate-300">
                  <EventTime value={event.occurredAt} />
                </span>
                {event.type === "request" ? (
                  <RequestDetails event={event} />
                ) : (
                  <p>{transitionText(event)}</p>
                )}
              </li>
            ))}
          </ol>
        )}
        <p className="mt-2 text-slate-600 dark:text-slate-300">
          本次运行仅保留近期记录。响应时间以代理接受上游响应为准。
        </p>
      </details>
    </div>
  );
}
