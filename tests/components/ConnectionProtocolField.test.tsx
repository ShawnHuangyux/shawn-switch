import { describe, expect, it, vi } from "vitest";
import { fireEvent, render, screen } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import {
  ConnectionProtocolField,
  protocolFailureHint,
} from "@/components/workspace/ConnectionProtocolField";
import type { ConnectionProtocol } from "@/lib/api/workspace";

const protocols = [
  ["messages", "Messages", "/messages"],
  ["chat", "Chat Completions", "/chat/completions"],
  ["responses", "Responses", "/responses"],
] as const;

describe("ConnectionProtocolField", () => {
  it.each(protocols)(
    "shows the selected %s protocol and endpoint without opening advanced settings",
    (value, label, endpoint) => {
      const onChange = vi.fn();
      render(<ConnectionProtocolField value={value} onChange={onChange} />);
      expect(screen.getByRole("combobox", { name: "协议" })).toHaveValue(value);
      expect(screen.getByText(`对应接口：${endpoint}`)).toBeVisible();
      expect(
        screen.getByRole("option", { name: new RegExp(label) }),
      ).toBeInTheDocument();
      expect(screen.getByText(/根据网关文档选择/)).toBeVisible();
      expect(screen.getByText(/不要根据客户端名称判断/)).toBeVisible();
      expect(onChange).not.toHaveBeenCalled();
    },
  );

  it("only changes the protocol explicitly selected by the user", async () => {
    const onChange = vi.fn();
    const { rerender } = render(
      <ConnectionProtocolField value="messages" onChange={onChange} />,
    );
    await userEvent.selectOptions(screen.getByLabelText("协议"), "responses");
    expect(onChange).toHaveBeenCalledExactlyOnceWith("responses");
    rerender(<ConnectionProtocolField value="responses" onChange={onChange} />);
    expect(screen.getByText("对应接口：/responses")).toBeVisible();
    expect(onChange).toHaveBeenCalledTimes(1);
  });

  it("respects the parent's disabled state", async () => {
    const onChange = vi.fn();
    render(
      <ConnectionProtocolField value="chat" onChange={onChange} disabled />,
    );
    expect(screen.getByLabelText("协议")).toBeDisabled();
    await userEvent.selectOptions(screen.getByLabelText("协议"), "responses");
    expect(onChange).not.toHaveBeenCalled();
  });

  it("does not forward an unsupported protocol value", () => {
    const onChange = vi.fn();
    render(<ConnectionProtocolField value="messages" onChange={onChange} />);
    fireEvent.change(screen.getByLabelText("协议"), {
      target: { value: "unknown" },
    });
    expect(onChange).not.toHaveBeenCalled();
  });

  it.each(protocols)(
    "offers actionable failure guidance for %s without diagnosing the cause",
    (protocol, label, endpoint) => {
      const hint = protocolFailureHint(protocol as ConnectionProtocol);
      expect(hint).toContain(label);
      expect(hint).toContain(endpoint);
      expect(hint).toContain("服务地址、协议及模型权限");
      expect(hint).toContain("核对网关文档");
      expect(hint).not.toContain("协议错误");
    },
  );
});
