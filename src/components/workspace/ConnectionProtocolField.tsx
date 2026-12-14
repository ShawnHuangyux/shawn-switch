import { useId } from "react";
import type { ConnectionProtocol } from "@/lib/api/workspace";

const protocols: Record<
  ConnectionProtocol,
  { label: string; service: string; endpoint: string }
> = {
  messages: {
    label: "Messages",
    service: "Anthropic 兼容服务",
    endpoint: "/messages",
  },
  chat: {
    label: "Chat Completions",
    service: "OpenAI 聊天兼容服务",
    endpoint: "/chat/completions",
  },
  responses: {
    label: "Responses",
    service: "OpenAI Responses 兼容服务",
    endpoint: "/responses",
  },
};

type Props = {
  value: ConnectionProtocol;
  onChange: (value: ConnectionProtocol) => void;
  disabled?: boolean;
};

export function ConnectionProtocolField({
  value,
  onChange,
  disabled = false,
}: Props) {
  const id = useId();
  return (
    <div className="space-y-2">
      <label htmlFor={id} className="block text-sm">
        网关接口协议
      </label>
      <select
        id={id}
        aria-label="协议"
        aria-describedby={`${id}-help`}
        className="w-full rounded-lg border border-slate-300 bg-white p-2 text-sm text-slate-900 dark:border-slate-700 dark:bg-slate-900 dark:text-slate-100"
        value={value}
        disabled={disabled}
        onChange={(event) => {
          const next = event.target.value;
          if (Object.hasOwn(protocols, next))
            onChange(next as ConnectionProtocol);
        }}
      >
        {Object.entries(protocols).map(([key, protocol]) => (
          <option
            key={key}
            value={key}
            className="bg-white text-slate-900 dark:bg-slate-900 dark:text-slate-100"
          >
            {protocol.label} · {protocol.service}
          </option>
        ))}
      </select>
      <div id={`${id}-help`} className="space-y-1 text-xs text-slate-500">
        <p>根据网关文档选择；不确定时向管理员确认，不要根据客户端名称判断。</p>
        <p>对应接口：{protocols[value].endpoint}</p>
      </div>
    </div>
  );
}

export function protocolFailureHint(protocol: ConnectionProtocol): string {
  const { label, endpoint } = protocols[protocol];
  return `请核对网关文档：当前为 ${label}（${endpoint}），检查服务地址、协议及模型权限。`;
}
