# Claude 桌面端接入故障转移 + 模型降级（开发计划）

## Context

现状核实结果（Windows / macOS 行为一致，代理层无平台分支）：

| 端 | 本地代理 | 供应商故障转移 | 模型降级 |
|---|---|---|---|
| Claude Code | ✅ | ✅ | ✅ |
| Codex | ✅ | ✅（官方订阅除外） | ✅（官方订阅除外） |
| Claude 桌面端 | ⚠️ 仅网关直通（`/claude-desktop`） | ❌ | ❌ |
| Hermes | —— | —— | —— **已决定整体砍掉，界面不留入口**（见末节） |

目标：让 Claude 桌面端（Win + Mac）在「代理模式」供应商之间享有与 Claude Code 相同的故障转移和全局广度优先模型降级，不影响 Claude Code / Codex 现有路由，不引入桌面端的 live 配置接管。

**时序要求**：在精简计划（`docs/trim-plan.md`）第二批合并之后再开工——两者都改 `app_config.rs` / `src/config/appConfig.tsx`，并行会冲突。本计划是对精简计划「路由红线」的**有意例外**，单独 PR、单独评审。

## 关键设计判断

1. **不要把 ClaudeDesktop 加进 `AppType::supports_local_proxy()`**（`src-tauri/src/app_config.rs:424`）。该谓词同时管「数据面路由」和「live 配置接管」，桌面端只能要前者；加进去后 `backup_live_config_strict` / `sync_live_to_provider` / `write_live_config_for_app`（`services/proxy.rs:1908/1422/2366`）会对桌面端直接报错，启动恢复（`lib.rs:1984`）和托盘 Auto 模式（`tray.rs:584`）也会误触发。
   → 新增 `AppType::supports_proxy_routing()` = `supports_local_proxy() || ClaudeDesktop`，只迁移数据面调用点。
2. **桌面端数据面其实已经就绪**：`handle_claude_desktop_messages` → `handle_messages_for_app` → `RequestContext::new`（`proxy/handler_context.rs:98-160`）已经走 `provider_router.select_providers("claude-desktop")`、按 `"claude-desktop:<id>"` 建熔断器、走 `RouteAttemptPlanner`。缺的只是：配置行、模型降级开关、控制面入口。
3. **降级改写与桌面端模型映射不冲突**：`map_proxy_request_model`（`claude_desktop_config.rs:686`）先把桌面端 route ID 映射成上游模型，降级覆盖在其后应用（`forwarder.rs:1565-1571`，变换后复检 `:1970-1986`），阶梯按**出站模型**解析。所以桌面端阶梯里填的是上游模型名（如 `deepseek-v4-flash`），不是 route ID。
4. **不自动切换「当前供应商」**：桌面端的 `inferenceModels` profile 只在 `apply_provider` 时写入。故障转移成功后保持当前供应商不变（`FailoverSwitchManager::do_switch` 在 `!enabled` 时已跳过，`proxy/failover_switch.rs:82-93`），启用故障转移时也不做 P1 热切换。

## 实施步骤

### PR 1 — 后端数据面（Rust）

1. **新谓词**：`app_config.rs` 加 `supports_proxy_routing()`。迁移以下调用点：
   - `proxy/model_fallback.rs:227` `provider_supports_model_fallback`
   - `commands/proxy.rs:14` `require_proxy_app`：拆成两个 —— 配置读写 / 健康度 / 熔断重置 / 统计用新谓词；`switch_proxy_provider`（`:329`）仍用旧谓词（桌面端走 `hot_switch_provider_inner` 会绕过 profile 重写，`services/proxy.rs:2964`）
   - `commands/failover.rs:14` `require_failover_app`
   - 其余 takeover 生命周期调用点（`services/proxy.rs:1148/1769`、`lib.rs:1984`、`tray.rs:159`、`commands/proxy.rs:30-37`）**不动**。
2. **DB 迁移 v19→v20**（`database/mod.rs:56` `SCHEMA_VERSION` → 20）：`proxy_config` 的 `CHECK (app_type IN (...))` 需加 `'claude-desktop'`，只能重建表。照抄 `migrate_v13_to_v14`（`database/schema.rs:1460-1562`，当年为 grokbuild 做的同样操作）：建新表 → 按 `has_column` 兜底拷贝全部列（含 v19 的 `max_ladder_depth` / `max_total_attempts` / `model_fallback_budget_seconds` / `model_fallback_ladder` / `timeout_triggers_model_fallback`）→ drop → rename → `INSERT OR IGNORE` 桌面端行。同步修改：
   - 新库建表与种子（`schema.rs:127`、`:154-189`）
   - `dao/proxy.rs` `init_proxy_config_rows`（`:419-470`）和 `ensure_proxy_config_row_exists`（`:376-388`，补 `"claude-desktop"` 分支，默认值同 claude）
   - 注意：当前无行时 `update_proxy_config_for_app` 是**静默 no-op**（`:303-372`），迁移前任何桌面端配置保存都不生效。
3. **故障转移队列准入**：`provider_router.rs:18` `provider_supports_failover` 对 `claude-desktop` 排除 Direct 模式供应商和桌面端官方供应商（它们没有 `claudeDesktopModelRoutes`，映射必失败）。复用 `claude_desktop_config` 里已有的模式判断函数。
4. **route 映射失败不再终止整条链**：`forwarder.rs:1523-1531` 桌面端映射失败目前返回 `ProxyError::InvalidRequest` → NonRetryable + Request 作用域（`:3221`），第二家没配某个 route 就会让整次请求失败。改为返回 Provider 作用域的可重试错误（沿用 `ProxyError::ConfigError` 的分类），跳到下一家。
5. **模型列表对齐当前供应商**：`handlers.rs:149-163` `handle_claude_desktop_models` 现在取 `select_providers(...).first()`，开启故障转移后可能是 P1 而非当前供应商，和 profile 的 `inferenceModels` 不一致。改为读取桌面端当前供应商（`settings::get_effective_current_provider`）。
6. **健康度清理**：代理停止时的全局清理（`services/proxy.rs:1790+` `stop_with_restore`）确认覆盖 `claude-desktop`；关闭桌面端故障转移时清理其 provider / model 健康度（复用 `:1343-1352` 的按 app 清理逻辑）。

### PR 2 — 控制面命令 + 前端

1. **启用故障转移的门槛**：`commands/failover.rs:187-189` `set_auto_failover_enabled` 要求 `config.enabled`（=接管）。桌面端改为：代理在运行 且 当前桌面端供应商为 Proxy 模式；并跳过 `:257-266` 的 P1 `switch_proxy_target`。
2. **前端应用分组**（`src/config/appConfig.tsx`）：新增 `ROUTING_APP_IDS` / `isRoutingAppId`（含 `"claude-desktop"`）；`PROXY_APP_IDS` / `isProxyAppId` 保持只表示「可接管」。`supportsModelFallback`（`:95-104`）加 `"claude-desktop"`，与 Rust 同步。
   - 改用新谓词：`ProxyTabContent.tsx:29`（`FAILOVER_APPS`，`grid-cols-4`→`5`）、`FailoverQueueManager.tsx`（类型放宽）、`ModelFallbackOptIn.tsx:38`、`ProviderCard.tsx:244,337,781`、`ProviderList.tsx:153`、`useDragSort.ts:85`
   - **不改**：`ProxyPanel.tsx:283`（接管开关）、`App.tsx:308` 的 `ProxyToggle` / `isProxyTakeover`（`App.tsx:1824`）——桌面端出现接管开关会直接报错。
3. **桌面端「路由已激活」信号**：新 hook（放 `src/hooks/useProxyStatus.ts` 旁），= 代理运行中 && 当前桌面端供应商 `claudeDesktopMode === "proxy"`。替代 `ProxyTabContent.tsx:189-190` 和 `ProviderList.tsx:153-166` 中对 `takeoverStatus` 的依赖（仅桌面端分支）。
4. **阶梯候选模型**：`modelFallbackHelpers.ts:51-96` `resolveProviderOutboundModels` 对桌面端读取 `meta.claudeDesktopModelRoutes[*].model`（签名需加 `meta`）；同一 helper 供 `AutoFailoverConfigPanel.tsx:60-71` 和 `ProviderCard.tsx:337-345` 使用。`ModelFallbackLadderEditor.tsx` 无需修改。
5. **供应商表单**：`ClaudeDesktopProviderForm.tsx` 在 `effectiveMode === "proxy"`（`:395`）时渲染 `<ModelFallbackOptIn>`，`outboundModels` 取自 route 行的 `model`；官方 / Direct 模式不显示。`meta.modelFallbackEnabled` 已通过 `...initialData.meta` 保留（`:776`）。
6. **i18n**：四个 locale 同步新增文案（桌面端故障转移门槛提示、「阶梯填上游模型名」提示）。

## 已知风险（写进 PR 描述）

- opus 档重复计费风险随扫描宽度增长，与 Claude Code 相同，仅 UI 警告。
- 故障转移后桌面端 UI 仍显示原当前供应商（设计如此）；用户需从健康度徽标判断实际流量去向。
- route ID 兼容依赖 `map_proxy_request_model` 的角色关键词兜底（opus/sonnet/haiku/fable）；各供应商 route 命名差异过大时仍会逐家跳过，最终耗尽预算。

## 验证

```bash
cd src-tauri && cargo test && cargo clippy --all-targets -- -D warnings
pnpm typecheck && pnpm test:unit
```

新增 / 修改测试：
- `src-tauri/tests/proxy_model_fallback.rs`：桌面端用例 —— 供应商 `claude_desktop_mode: Proxy` + `claude_desktop_model_routes`，POST `/claude-desktop/v1/messages`，带 `Authorization: Bearer <get_or_create_gateway_token>`；覆盖 ①跨供应商同模型故障转移 ②阶梯下探 ③第二家缺 route 时跳过而非整链失败 ④降级覆盖在映射之后生效
- `schema.rs` 仿 `:3491` 写 v19→v20 迁移测试（老库带 ladder 数据升级后不丢失）；`database/tests.rs:390-521` 版本号断言
- `proxy_commands.rs`：桌面端 get/update config 往返
- 内联：`model_fallback.rs:696`、`commands/failover.rs:44`、`provider_router.rs:389-548`（Direct / 官方排除）、`forwarder.rs:4575`、`lib.rs:2441`（启动恢复**不含**桌面端）
- 前端：`ProxyTabContent.apps.test.ts`、`ModelFallbackOptIn.test.tsx`、`ClaudeDesktopProviderForm.test.tsx`、`modelFallbackHelpers.test.ts`、`ProviderList.test.tsx`
- 回归：所有 Claude Code / Codex 的既有路由测试不改断言、全部通过

手工冒烟（**macOS 和 Windows 各跑一遍**）：
1. 两个 Proxy 模式桌面端供应商入队 → 开代理 → 开桌面端故障转移 → 让第一家返回 529 / 额度错误 → 桌面端对话不中断，健康度徽标显示切换
2. 配置桌面端阶梯（上游模型名）→ 让所有供应商的首档模型失败 → 观察降级到次档
3. 关代理 → 桌面端 profile 不被改写、Claude Code / Codex 接管状态不受影响
4. 旧版本数据库（v19）启动 → 自动迁移成功，Claude Code 的阶梯配置完好

## 附：Hermes 砍除要求（给精简计划执行者的补充）

用户已确认砍掉 Hermes，且**界面上不得残留任何入口**以免误会。`docs/trim-plan.md` 第 3 节的兜底条款（「若删 `AppType::Hermes` 导致红线文件编译失败，保留枚举变体」）只允许保留后端枚举，前端必须全部清除：应用切换器、`AppVisibilitySettings`、托盘菜单、deeplink 导入（遇到 hermes 链接给出「不支持」提示而不是崩溃）、供应商预设（`src/config/hermesProviderPresets.ts`）、`HermesFormFields` / `HermesMemoryPanel`、i18n 文案。数据库里的 hermes 供应商行保留但不显示。
