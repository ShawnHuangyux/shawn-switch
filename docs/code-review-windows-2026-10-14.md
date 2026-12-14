# 代码审查与 Windows 安装包交付（2026-10-14）

审查基于当前工作区，包括原有未提交的业务工作台变更。保留原有修改，未提交或推送代码，未读取真实客户端凭据、启动真实客户端或覆盖用户配置。重点检查前端操作状态、共享连接所有权、数据库保存、激活/恢复、平台路径及安装包构建。此为重点代码审查，不代表全项目不存在其他缺陷。

## 本轮发现及修复

| 优先级 | 问题及影响 | 修复位置与验证 |
| --- | --- | --- |
| P1 | Windows 工作台沿用 `.app`、`osascript` 和 `open`，已安装客户端可能显示未安装且无法启动。 | `src-tauri/src/services/workspace.rs` 与 `workspace_platform.rs`：补 Windows `.exe/.cmd` 候选、常见独立桌面安装目录、精确进程检测及 OS 参数启动。7 项平台测试通过；未进行实机启动验收。 |
| P1 | Desktop 激活写 Windows 平台文件，但工作台备份硬编码 macOS 配置路径；恢复遗漏实际 Windows 配置。 | `claude_desktop_config.rs:217` 暴露实际四个配置文件路径，`workspace.rs:1014` 复用相同解析器；路径回归测试通过。 |
| P1 | 普通供应商编辑仅检查传入的共享标记；删除标记后可覆盖已有工作台记录并破坏共享绑定。 | `services/provider/mod.rs:2585` 在写入前检查持久化记录，add/update 及重命名目标均保护；`database/dao/providers.rs:192` 原始行检查，事务内保存阻止移除标记。3 个回归先失败再通过，断言数据库、live 文件和 current 不变。 |
| P1 | 激活请求被拒绝且后端没有操作记录时，前端保留乐观 running 并持续轮询。 | `BusinessWorkspace.tsx:379` 查询 durable run 后判断，确认不存在才解除等待；不确定或已有运行时禁止重复应用；终态刷新客户端状态。3 个回归先失败再通过。 |

本轮后端修改经过独立复审，未发现新增 HIGH/CRITICAL 问题。共享投影内部保存仍保持引用且不重复落盘解析后的凭据。

## 尚待处理的审查项

1. **P2，代理准备期间外部编辑可能丢失。** `workspace.rs:1162` 的 `prior_owned` 还将“当前供应商属于工作台”视为可跳过指纹冲突。已有绑定更新时，外部程序在代理准备的 await 期间修改文件，其更改仍可能被覆盖。直接删除此分支会破坏正常旧代理恢复；应让代理恢复返回确定写入的预期指纹，再据此判定所有权。本轮未扩展这个跨服务协议。
2. **P2，Linux 自定义窗口控制回归。** `App.tsx:811` 默认工作台没有传统界面 `App.tsx:599` 的窗口按钮。Linux 启用 `useAppWindowControls` 后系统装饰被移除，工作台缺少关闭/最小化/最大化入口。Windows 保留系统窗口装饰，不受此项影响。
3. **P2，旧验证结果显示过期。** `BusinessWorkspace.tsx:273` 发起验证后仍可编辑保存连接；旧请求返回可重新显示旧 revision 的“验证通过”。应在结果落地前核对连接、revision 与选择快照。实际激活仍重新验证，不将此 UI 状态等同真实配置成功。
4. **测试覆盖率未达到全项目 80% 要求。** 前端全项目行覆盖 55.54%，语句 54.95%，分支 53.37%，函数 47.48%。本轮重点工作台行 90.14%、语句 88.17%、分支 80.56%、函数 84.70%。未缩小全项目统计范围来伪造达标；Rust 未统计覆盖率。
5. **构建依赖存在安全告警。** `pnpm audit` 返回 high 1 / moderate 1，路径均经过构建依赖 Tailwind CSS：`braces@3.0.3` 嵌套模式导致栈耗尽（GHSA-vfj7-8cjw-p6xm，审计未提供可用修复版本）；`postcss-selector-parser@6.1.3` 选择器解析 CPU 耗尽（GHSA-rj75-hqrm-r3gf，修复版本 >=7.1.6，涉及主版本变化）。这些属于构建工具链风险，本轮未未经验证强制跨主版本升级。

## 完成的验证

| 检查 | 最终结果 |
| --- | --- |
| TypeScript 类型检查、前端格式检查 | 通过 |
| 前端全量 Vitest + V8 覆盖率 | 84 文件，529 项通过 |
| 工作台专项回归 | 5 文件，34 项通过 |
| 精简合同测试 | 13 项通过 |
| invoke / 翻译合同扫描 | 通过，189 文件、141 handlers、137 invokes、853 locale keys；动态翻译提示保留 |
| Rust 全量单元及集成测试 | 13 个测试程序，2087 项通过，2 项原有可选性能测试 ignored |
| Rust 格式检查 | 通过 |
| `cargo clippy --all-targets -- -D warnings` | 通过 |
| `git diff --check` | 通过 |
| Windows x64 release + NSIS | 成功生成；附带源文件摘要和安装包 SHA-256 |
| Windows 实机安装、窗口/CLI 交互、配置恢复、真实模型请求 | **未执行**，当前主机为 macOS |

初轮 Rust 网络测试受到沙箱禁止绑定 loopback 端口影响，允许本地端口后全量通过；未将环境失败伪装为成功。pnpm 校验正常完成，没有关闭签名、TLS 或包完整性校验。

## 安装包与使用边界

- 交付文件：`release/CC-Switch-3.92.0-Windows-x64-setup.exe`。
- SHA-256：同目录 `.exe.sha256`；构建信息与源文件摘要：`windows-build-manifest-2026-10-14.json`。
- 应用主体为 PE32+ AMD64 Windows GUI；NSIS 安装器引导程序本身为 PE32，此为 NSIS 常见形式，安装应用仍为 x64。
- 未提供 Windows Authenticode 代码签名，系统可能提示未知发布者。WebView2 安装流程由 Tauri 默认 NSIS 模板处理；实际联网安装尚未验证。
- 新工作台检测常见独立 `.exe` 安装；Microsoft Store Codex 包激活暂不支持，界面明确说明。高级供应商配置入口仍可使用。
- 业务连接凭据沿用后端明文 SQLite 存储，未声称加密或 Windows Credential Manager 支持。
- updater 已关闭。构建输出保留 `__TAURI_BUNDLE_TYPE` 缺失的 Tauri 警告；此警告涉及 updater 类型补丁，不能据此声称安装运行已验证。
- 不让上游 CC Switch 打开此 fork 的数据目录；数据库 schema 编号与上游同编号不等价，详见 README。

## 在这台 Mac 复现构建

```bash
bash scripts/build-windows-from-macos.sh
```

脚本使用当前已安装的 Rust Windows target、cargo-xwin、LLVM、Windows SDK 缓存和 NSIS；不安装工具、不更改全局配置、不自动接受新的 SDK 许可。macOS Tauri CLI 的 `--bundles` 参数只接受本机平台类型，因此使用临时 JSON overlay 选择 NSIS。Rust 内置 `lld-link` shim 的 flavor 参数冲突由临时 wrapper 处理，退出后清除 wrapper。

当前记录源代码构建及静态包检查通过；若用于日常工作，下一步应在 Windows 测试机完成真实安装、Claude CLI 输入输出、Desktop 激活/恢复和卸载验收。
