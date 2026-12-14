import type {
  RouteCause,
  RouteRequest,
  RouteStep,
  RouteStop,
  RouteTransition,
} from "@/lib/api/workspace";

const causes: Record<RouteCause, string> = {
  timeout: "等待响应超时",
  sustained_slow: "持续响应缓慢",
  cooldown: "路由处于冷却",
  probe_in_flight: "已有恢复探测在进行",
  circuit_open: "路由已熔断",
  model_rejected: "模型被拒绝",
  provider_unavailable: "服务提供方不可用",
  multiple_priority_routes: "多个优先路由不可用",
  unknown: "原因待确认",
};
const stops: Record<RouteStop, string> = {
  exhausted: "候选路由已用尽",
  budget: "已到达请求时间预算",
  attempt_cap: "已达到尝试次数上限",
  scan_limit: "已达到候选扫描上限",
  depth_limit: "已达到备用层数上限",
  all_deferred: "所有候选路由均已暂缓",
  request_stopped: "请求已提前终止",
  unknown: "停止原因待确认",
};
const profiles: Record<string, string> = {
  streaming: "流式路由",
  streaming_reasoning: "流式推理路由",
  non_streaming: "非流式路由",
  non_streaming_reasoning: "非流式推理路由",
};
function label(
  labels: Record<string, string>,
  key: string | null,
  fallback: string,
) {
  return key && Object.prototype.hasOwnProperty.call(labels, key)
    ? labels[key]
    : fallback;
}
export function causeText(cause: RouteCause | null) {
  return label(causes, cause, "原因待确认");
}
export function requestText(
  event: RouteRequest,
  subject?: "最近请求" | "上次绑定的请求",
) {
  const model = event.responseModel ? ` ${event.responseModel}` : "";
  const prefix = subject ?? "请求";
  switch (event.result) {
    case "primary_response":
    case "fallback_response": {
      const tier = event.result === "primary_response" ? "主模型" : "备用模型";
      return subject
        ? `${prefix}由${tier}${model} 响应`
        : `${tier}${model} 已开始响应`;
    }
    case "cancelled":
      return `${prefix}已由客户端取消`;
    default:
      return `${prefix}未取得响应`;
  }
}
export function failurePresentation(event: RouteRequest, editable: boolean) {
  const cause = event.lastFailure ?? event.cause;
  const stop = event.allCandidatesFailed
    ? "主备均已尝试并失败"
    : label(stops, event.stop, "");
  const reason = [stop, causeText(cause)].filter(Boolean).join(" · ");
  const action =
    (event.stop === "all_deferred" || !event.lastFailure) &&
    (cause === "cooldown" || cause === "probe_in_flight")
      ? "retry_later"
      : cause === "model_rejected" && editable
        ? "edit"
        : "diagnose";
  return { reason, action };
}
export function stepText(step: RouteStep) {
  const model = step.model ?? "此路由";
  const tier = step.tier === 0 ? "主模型" : `备用 ${step.tier}`;
  switch (step.disposition) {
    case "response_started":
      return `${tier} · ${model} 已开始响应`;
    case "skipped":
      return `${tier} · 本次跳过 ${model}：${causeText(step.cause)}`;
    default:
      return `${tier} · ${model} 请求失败：${causeText(step.cause)}`;
  }
}
export function transitionText(event: RouteTransition) {
  const route = `${event.model}（${label(profiles, event.profile, "该路由")}）`;
  switch (event.change) {
    case "cooling_started":
      return `${route}已进入延迟冷却 · ${causeText(event.cause)}`;
    case "probe_progress":
      return `${route}恢复探测取得进展`;
    case "priority_restored":
      return `${route}已退出延迟冷却`;
    default:
      return `${route}状态已变化`;
  }
}
