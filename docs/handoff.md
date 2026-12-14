# CC Switch 工作台交接

更新于 2026-12-14 · 版本 3.92.0 · 分支 `main` · HEAD `51df3ee4` · 依据当前本地工作区

**接手先确认源码完整。** 当前产品让用户保存公司模型连接，为四个客户端分别选择主备模型，检查并应用配置，再启动客户端、查看请求表现或恢复配置。工作台的前端、Rust 服务和多组测试仍是未跟踪文件。仅克隆 HEAD、复制 Git 补丁或执行 `git archive HEAD` 都会遗漏核心实现。

## 1. 接手第一步

1. 在仓库根目录运行 `git status --short --branch` 和 `git ls-files --others --exclude-standard`，保留现有修改、删除和未跟踪源码。不要执行 `git clean` 或硬重置。
2. 确认 [工作台页面](../src/components/workspace/BusinessWorkspace.tsx)、[IPC 定义](../src/lib/api/workspace.ts)、[命令](../src-tauri/src/commands/workspace.rs)、[服务](../src-tauri/src/services/workspace.rs) 和 [浏览器夹具](../tests/e2e/README.md) 齐全。移交时逐项审阅源码、锁文件、测试、脚本和文档，排除个人配置、密钥、运行日志和构建缓存。
3. 本机 `release/windows-build-manifest-2026-12-01.json` 的 `sourceFileHashes` 共 600 项，本次逐项计算 SHA-256，全部相符。该清单仅覆盖列出的文件，无法排除工作区新增内容。接手后若无本地 release 目录，先索取对应构建清单或源码快照。
4. 先跑第 5 节的本地检查。原生调试用隔离用户环境，提前备份应用数据与客户端配置。启动时会执行状态恢复，点击检查或应用可能向上游发请求并消耗额度。

## 2. 用户实际能做什么

[App.tsx](../src/App.tsx) 默认挂载 BusinessWorkspace、深链导入对话框和模型降级通知。LegacyApp 保留了旧供应商和设置界面，工作台没有通往它的入口。README、旧裁剪计划和包描述中的三客户端范围已过时。

| 用户操作 | 当前行为与边界 |
| --- | --- |
| 建立连接 | 新建、编辑、切换或通过深链导入。填写名称、Base URL、密钥，选择 Messages、Chat Completions 或 Responses。编辑时密钥留空沿用旧值。深链导入供应商后若连接保存失败，按提示补建连接。 |
| 选择模型 | 可刷新列表或手填模型 ID。每个客户端可设置主模型和有序备用模型。后端每份策略最多 10 条链，每链含主模型最多 5 个模型。切换连接保留各自草稿。 |
| 检查与应用 | 可以批量应用、取消、仅重试失败项。逐客户端记录结果，取消后已成功项保留。更新连接会产生新修订，已绑定客户端需要重新应用才能改用新修订。 |
| 打开客户端 | 单卡可应用并打开。Codex 有待应用变更时，先应用并回读最终绑定，失败或状态不确定时阻止启动。批量打开所选已配置应用沿用已应用配置。 |
| 诊断与恢复 | 查看绑定、可靠性记录和路由事件，复制诊断，按客户端恢复。外部修改导致文件指纹不符时，先比较差异，再决定如何保留用户改动。 |
| 偏好 | 主题、托盘、开机和静默启动、配置与日志目录。托盘切换也会改变当前状态，注意窗口重新聚焦时的刷新。 |

### 客户端路由差异

下表描述工作台托管配置。客户端侧协议与连接选择的上游协议可以不同，转换由本地代理负责。

| 客户端 ID | 客户端侧路径 | 验收重点 |
| --- | --- | --- |
| Claude Code · `claude` | Messages 上游且无有效备用链时可直连。跨协议或启用有效降级策略时走代理 | 选择项目目录，在新会话检查最终模型 |
| Codex · `codex` | 始终经本地 Responses 路由，即使上游也用 Responses | 核对实际模型与备用链。仅当本地路由的 high 探测通过才向模型目录发布 high，失败时保留标准模式 |
| Claude Desktop · `claude-desktop` | 专用网关前缀 `/claude-desktop/v1`，Messages | 检查重启生效、退出和再次启动后的路由恢复 |
| Hermes · `hermes` | 专用网关前缀 `/hermes/v1`，Responses | 检查 CLI 发现、配置保留和新会话请求 |

工作台托管的 Codex、Claude Desktop 和 Hermes 在网关停止时会被启动检查拦截。**模型列表可读、探测成功、配置已写入、启动请求已提交、真实任务完成是五个不同的验收结果。**

## 3. 代码架构与定位

```mermaid
%%{init: {"theme":"base","themeVariables":{"background":"#101827","primaryColor":"#1e344b","primaryTextColor":"#f1f5f9","primaryBorderColor":"#7dd3fc","lineColor":"#94d8ff","edgeLabelBackground":"#162235","textColor":"#f1f5f9"}}}%%
flowchart TD
  UI["React 工作台与深链导入"] --> API["TypeScript 工作台 API"]
  API --> IPC["Tauri 命令层"]
  IPC --> S["Rust 工作台服务"]
  S --> DB[("SQLite 连接修订、绑定与操作记录")]
  S --> CFG["配置快照、写入与恢复"]
  CFG --> C["四个受管客户端"]
  S --> P["本地代理服务"]
  C --> P
  C --> D["Claude Code 可直连"]
  D --> U["上游模型服务"]
  P --> R["协议转换、路由与模型降级"]
  R --> U
  R --> E["请求证据与模型观测"]
  E --> DB
```

| 要改的行为 | 从哪里开始读 |
| --- | --- |
| 页面交互、异步刷新、按钮状态 | [BusinessWorkspace.tsx](../src/components/workspace/BusinessWorkspace.tsx) 的 refresh、activate、launch、openSelected，配合 [bindingPresentation.ts](../src/components/workspace/bindingPresentation.ts) 和 [draftStorage.ts](../src/components/workspace/draftStorage.ts) |
| 前后端字段和命令 | [workspace.ts](../src/lib/api/workspace.ts) → [commands/workspace.rs](../src-tauri/src/commands/workspace.rs) → [lib.rs](../src-tauri/src/lib.rs) 注册。新增命令同步检查三处和模拟 IPC |
| 模型发现、验证和推理能力 | [workspace_discovery.rs](../src-tauri/src/services/workspace_discovery.rs)、[workspace_probe.rs](../src-tauri/src/services/workspace_probe.rs)、[workspace_codex_effort.rs](../src-tauri/src/services/workspace_codex_effort.rs) |
| 应用、启动和回滚 | [services/workspace.rs](../src-tauri/src/services/workspace.rs) 搜索 activate、needs_proxy、probe_native、launch_client、restore_client_target。平台差异见 [workspace_platform.rs](../src-tauri/src/services/workspace_platform.rs) |
| 客户端文件 | [config.rs](../src-tauri/src/config.rs)、[codex_config.rs](../src-tauri/src/codex_config.rs)、[claude_desktop_config.rs](../src-tauri/src/claude_desktop_config.rs)、[hermes_config.rs](../src-tauri/src/hermes_config.rs) |
| 请求走错模型或降级异常 | [proxy 目录](../src-tauri/src/proxy/) 按 server → handlers → handler_context / provider_router → forwarder → providers 排查。model_fallback 管模型级降级与熔断，和供应商级熔断分开 |
| 请求结果与耗时 | proxy 下的 request_evidence、model_observations、model_latency → workspace_reliability → [WorkspaceReliability.tsx](../src/components/workspace/WorkspaceReliability.tsx) 和 [WorkspaceRouteEvents.tsx](../src/components/workspace/WorkspaceRouteEvents.tsx) |

## 4. 修改时要守住的状态边界

- **草稿与生效配置分开。** 前端按连接把模型草稿存入 localStorage。后端以 connectionId、appliedRevision 和客户端绑定判断生效配置。可靠性查询也携带绑定信息，避免把旧记录归到当前草稿。后台读取晚于保存返回时，不能覆盖新状态。
- **修订与凭据一起管理。** 默认数据库为 `~/.cc-switch/cc-switch.db`，设备偏好为 `~/.cc-switch/settings.json`。SQLite 的 settings 表中，`business_workspace_v1` 保存工作台状态。保存时检查预期修订，历史修订保留原地址、协议与密钥。托管 Provider 通过 `ccSwitchWorkspace` 引用修订，由 resolve_provider 解析。工作台凭据以明文存入 SQLite，未使用系统钥匙串加密。数据库、备份和快照按含密钥数据保护，分享诊断前复查脱敏。
- **应用可部分成功。** 后端用 operationId 与请求内容摘要识别重复提交。提交后若状态读取失败，先用 workspace_status 或 workspace_run 回读，确认结果后再重试。不要直接重复写文件或沿用旧状态启动。
- **恢复前校验所有权。** 写入前比较快照，恢复前核对修订、目标操作及文件指纹。遇到 needs_repair 或 needs_recovery，保留现场并查看诊断。启动恢复顺序可从 lib.rs 的 recover_interrupted、resume_desktop_after_startup 和 reconcile_after_startup 追踪。

## 5. 本地开发与验证

工具版本见 [.node-version](../.node-version)、[package.json](../package.json) 和 [rust-toolchain.toml](../rust-toolchain.toml)。Node 22.12.0、pnpm 10.12.3、Rust 1.95，桌面端使用 Tauri 2，前端使用 React 18、TypeScript 和 Vite。首次安装执行 `pnpm install --frozen-lockfile`，原生构建另需对应平台的编译工具链。

在仓库根目录执行以下检查。Rust 测试使用隔离环境，真实上游探测单独安排。

```sh
pnpm typecheck
pnpm test:unit
node --test scripts/check-trim-contract.test.mjs
node scripts/check-trim-contract.mjs
pnpm format:check
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo test --manifest-path src-tauri/Cargo.toml --locked
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
```

- **桌面联调**用 `pnpm dev`。单独运行 `pnpm dev:renderer` 只启动 Vite，缺少原生 IPC。
- **浏览器回归**按 [E2E 说明](../tests/e2e/README.md) 启动夹具，访问 [本地工作台](http://127.0.0.1:4317/tests/e2e/workspace-harness.html)。覆盖连接编辑、草稿、绑定、降级、可靠性和 Hermes。夹具使用真实 React 与模拟 IPC。
- **打包**用 `pnpm build` 构建当前平台。macOS 交叉构建 Windows x64 NSIS 见 [构建脚本](../scripts/build-windows-from-macos.sh)，需要 cargo-xwin、LLVM 和 NSIS。版本号多次复用，交付时记录日期、目标架构、源码清单和安装包 SHA-256。

### 验证记录与下一轮优先级

| 证据 | 已确认的范围 |
| --- | --- |
| 2026-12-14 本次交接 | TypeScript 通过，Vitest 98 个文件共 687 项通过，契约测试 13 项通过，契约扫描 PASS，仍有动态翻译提示。本次未重跑 Rust、浏览器、打包或真实客户端验收。 |
| [2026-12-01 macOS 审查](code-review-macos-2026-12-01.md) | 当时 Rust 2299 项通过、3 项跳过。Chromium 和 WebKit 使用模拟 IPC。Apple Silicon 安装副本在隔离目录启动并显示工作台，使用 ad-hoc 签名，未经公证。Windows 构建清单不能证明 Windows 实机运行。 |

1. **优先验证真实链路。** 在授权测试连接上，用 Codex 修改主备模型后单卡打开，核对回读绑定、实际请求模型和真实任务结果。再测网关停止、失败重试、外部修改后的恢复保护。其余三端按第 2 节逐一记录结果。Windows 重点覆盖 [Store 版 Codex](windows-store-codex-routing-fix.md) 和 [工作台路由](windows-workspace-routing-fix.md)。
2. **补齐质量证据。** 12 月 1 日前端行覆盖率为 59.23%，低于 80% 目标，Rust 全仓覆盖率未测。优先补应用失败、状态回读、恢复冲突与跨协议降级测试。重新运行 `pnpm audit --prod` 和 RustSec 审计，复核历史报告中 Zod 与 i18next 的告警。
3. **整理交付基线。** 先确认未跟踪源码纳入移交，再同步 README 与包描述。历史设计可参考 [工作台契约](business-workspace-contract.md)、[模型降级](workspace-model-fallback-execution.md) 和 [可靠性观测](workspace-reliability-observability.md)，行为差异以当前入口、服务和测试为准。
