# cc-switch 极简版 · 最终瘦身与出包方案（v4）

> 生成：2026-10-12，基于 `trim/batch-3-power-features` @ `a68e4355` 实测。
> **方向调整（仓库主人 2026-10-12 拍板）**：只保留 cc-switch 的**模型路由基础能力**和后来自研的**模型路由降级**，其余功能尽可能砍掉；**个人自用**，保留 CC Switch 身份，不对外分发。
> 本文**取代** `docs/trim-batch3-plan-v3.md` 的剩余部分（§4.3、§4.4、收尾、合并），并覆盖 `docs/trim-plan.md` 第 5 节"明确保留"中与本文冲突的条目。红线、门禁、提交规范的写法沿用 `docs/trim-batch3-plan-v2.md` 第 2、3 节，本文第 2 节列出变化。

---

## 0. 现状

- 分支 `trim/batch-3-power-features`，HEAD `a68e4355`，工作区干净。相对 `main`：25 个提交，333 文件，+2,159 / −112,693。
- 已完成：batch-1、batch-2、§4.1、§4.1-fix、§4.2、§4.5、§4.8、review 修复。
- 门禁（HEAD 实测）：typecheck 0；vitest 98 文件 / 627 用例；format 通过；clippy 通过；cargo test lib 2099 passed，含集成套件 2209 passed / 0 failed。
- 本机实际数据（只读查询）：`~/.cc-switch/cc-switch.db` 为本 fork 的 schema **v19**；供应商 claude 2、claude-desktop 1、codex 3、gemini 1、hermes 1；所有应用 `live_takeover_active = 0`（没有应用处于代理接管中）；`/Applications/CC Switch.app` 为本 fork 3.90.0。

---

## 1. 保留 / 砍掉清单（仓库主人已确认）

### 1.1 保留

| 类别 | 内容 |
|---|---|
| 应用 | **Claude Code、Codex、Claude Desktop** |
| 路由核心 | 供应商增删改、切换与 CLI 配置写入、通用配置片段、托盘快速切换；本地代理与接管、故障转移队列、熔断、整流器、全局出站代理 |
| 模型降级 | 全局降级阶梯、`model_route_health` 熔断健康度面板、预算/深度配置 |
| 认证 | 认证中心（Codex OAuth 多账号、Copilot、xAI OAuth——这些是经代理路由的供应商类型） |
| 附属（仓库主人选择保留） | `ccswitch://` 链接导入、连通性检查（卡片测试按钮 + 配置）、本地导入导出与备份界面、端点测速/候选端点管理 |
| 附带保留 | 只读环境变量冲突提示、Claude 插件配置（`claude_plugin.rs`）、Codex 历史会话归桶迁移（启动时自动运行，与 Codex 切换绑定）、模型列表拉取、日志配置、目录设置、主题/窗口/轻量模式/开机自启 |
| 数据安全 | 数据库迁移链、迁移前自动备份、`~/.cc-switch` 数据目录不变 |

### 1.2 砍掉

| # | 内容 | 节 |
|---|---|---|
| 1 | Gemini CLI、Grok Build 两个应用（按 batch-2 方式退役） | S1 |
| 2 | 全部余额/额度查询：用量查询配置弹窗（含 JS 脚本与 `rquickjs`）、DeepSeek 等余额、Kimi/GLM 套餐额度、官方订阅额度、Copilot/Codex/xAI 额度条、托盘用量后缀、自动查询（**取代 v2/v3 的 §4.3**） | S2 |
| 3 | 用量面板：请求日志、统计、趋势图、定价配置、models.dev 同步 | S3 |
| 4 | 第三方中转预设（`aggregator` + `third_party` 两类）、赞助标记、推广文案、推荐码链接、无用厂商图标 | S4 |
| 5 | 自动更新、"检查更新"、所有指向上游的链接 | S5 |
| 6 | 日文、繁体中文界面（保留简体中文 + 英文） | S6 |
| 7 | "agents" 占位页；batch-1 遗留的死文件与无用依赖 | S7 |

**"官方预设"的口径**：保留 `official`（Claude / OpenAI / Claude Desktop 官方）、`cn_official`（DeepSeek、智谱、Kimi、MiniMax、火山、百炼、千帆、StepFun 等厂商官方 API，每个应用约 22 个）、`cloud_provider`（AWS Bedrock 2 个）；删除 `aggregator` 与 `third_party` 两类中转站（每个应用约 50 个）。如仓库主人要更严（只留 3 个 `official`），S4 第 1 步改成只保留 `official` 即可。

**已知且接受的代价**：
- 砍掉用量面板后，应用内看不到请求日志和费用；观察路由/降级效果只剩"模型降级健康度面板"、供应商健康徽标和日志文件。代理仍照常把请求写进 `proxy_request_logs`（红线，不动），以后想加回面板时数据还在。
- Gemini CLI / Grok Build 退役后，CC Switch 不再写它们的配置；本机那 1 个 Gemini 供应商留在库里但不显示；`~/.gemini` 保持最后一次写入的状态。
- 余额额度全砍后，旧供应商 meta 里的 `usage_script` 配置在下次保存该供应商时被丢弃。

---

## 2. 红线与受控例外（相对 v2 第 2 节的变化）

**仍是红线（逻辑不许改）**：`src-tauri/src/proxy/**`、`services/proxy.rs`、`database/schema.rs`、`migration.rs`、`dao/proxy.rs`、`codex_config.rs`、`commands/auth.rs`、`model_capabilities.rs`、`model_route_health` 相关、前端 `components/proxy/**`、`ModelFallbackHealth.tsx`、`ProviderHealthBadge.tsx`、`FailoverPriorityBadge.tsx`、`forms/ModelFallbackOptIn.tsx`、`modelFallbackHelpers.ts`、`settings/{ProxyTabContent,RectifierConfigPanel,GlobalProxySettings}.tsx`、`AppType` 9 个变体及 serde/`FromStr`、退役应用结构体字段、供应商 deeplink 导入流程。

**不再是红线**：`src/components/usage/**`（S3 整体删除，`ConnectivityCheckConfigPanel.tsx` 迁出保留）。

**重要约束——Gemini/Grok 只能"表层退役"**：`gemini_config.rs` 被 `services/proxy.rs` 使用，`grok_config.rs` 被 `services/proxy.rs` 和 `proxy/providers/codex.rs` 使用；`proxy/providers/transform_gemini.rs` 等是路由协议转换，Claude/Codex 下的供应商也可能用到。所以 S1 **不删**这些后端模块和红线文件里的 Gemini/Grok 分支，只撤 UI、入口和 `active()`。受保护测试 `tests/provider_service.rs`、`tests/provider_commands.rs` 在服务层直接调 Gemini/GrokBuild，保持不改照样能过。

**新增受控例外**（每处在提交正文逐条列出）：

| 红线文件 | 允许的改动 | 节 |
|---|---|---|
| `commands/provider.rs` | 删 `queryProviderUsage`、`testUsageScript`、`resolve_native_credentials`、`resolve_coding_plan_credentials`、`query_provider_usage_inner` 及 `TEMPLATE_TYPE_*` 常量与 `mod native_query_credentials_tests`（全部只服务额度查询） | S2 |
| `services/provider/mod.rs` | 删 `query_usage` / `test_usage_script` 包装、`mod usage;` 与 `validate_usage_script` 调用 | S2 |
| `services/provider/usage.rs` | 整个删除 | S2 |
| `proxy/**`、`services/proxy.rs`、`services/provider/**` 中因调用方被删而变成死代码的函数（预计如 `proxy/providers/copilot_auth.rs` 的 `fetch_usage` / `fetch_usage_for_account`、`services/provider/mod.rs:4944` 的 `scrub_leaked_gemini_common_config`） | **只允许**加 `#[allow(dead_code)]` 并写一行注释说明原因，**不许删函数、不许改逻辑** | S1、S2、S3 |
| `lib.rs` | 删 updater 插件注册、被删命令的注册、只服务退役应用的启动任务调用（见 S1 第 3 步） | S1、S2、S3、S5 |
| `components/proxy/RoutingActivationBrand.tsx:88` | 只把 ccswitch.io 链接改为纯文本或删掉该 `<a>` 元素（展示用，不涉路由逻辑） | S5 |

**本次预先授权**：上表最后三行属于机械性改动，执行者不需要再停下来问；**除此之外**的红线文件编译错误，照旧停下来问。

---

## 3. 门禁

同 v2 第 3 节（typecheck、vitest、format:check、clippy `-D warnings`、`cargo test --all-targets`、正反 invoke 扫描、i18n 一致性、红线 diff）。变化：
- S6 之后 i18n 一致性只比较 `en` 与 `zh` 两个文件。
- 每节提交正文写清：删了哪些功能、受控例外清单、删掉的测试及数量、门禁实跑数字。
- 提交前 `git diff --cached` 自查一遍（上一轮出过整段重复粘贴的问题，门禁抓不到）。

---

## 4. 执行顺序

```
S1 退役 Gemini/Grok → S2 额度查询 → S3 用量面板 → S4 预设 → S5 更新与上游链接 → S6 语言 → S7 死代码 → S8 收尾 → S9 出包
```

S1 放最前：它会删掉 Gemini/Grok 的表单和预设文件，后面 S2/S4 就不用再处理这两个应用。每节一个提交，提交信息 `trim(min): S<n> <英文短语>`。

---

### S1 退役 Gemini CLI 与 Grok Build（batch-2 模式）

**后端**
1. `app_config.rs`：`is_retired()` 加入 `Gemini`、`GrokBuild`；`active()` 只剩 `Claude`、`ClaudeDesktop`、`Codex`。`FromStr`/serde 不变。
2. 已有的 `ensure_app_active` 守卫（`commands/provider.rs` 等）自动对这两个应用返回 `app_retired`；deeplink 对 `app=gemini` / `app=grokbuild` 走已有的退役错误路径。逐个确认其他接收 `app` 参数的命令（`commands/config.rs`、`commands/proxy.rs`、`commands/failover.rs` 等）对退役应用的行为：红线文件里**不加**新守卫，只在非红线命令里加。
3. `lib.rs` 启动流程：凡是"对每个应用做一遍"的循环已用 `active()`，自动跳过；`scrub_leaked_gemini_common_config` 这类只服务 Gemini 的启动任务删除调用（函数若在红线文件里变成死代码，按第 2 节加属性）。
4. 托盘：通过 `active()` 自动不再出现两个应用；确认无硬编码残留。
5. 环境变量冲突检测：`env_checker.rs` 关键字表删 gemini/grokbuild 两项，前端 `checkAllEnvConflicts` 的应用列表改为 `["claude","codex"]`。
6. MCP 同步兼容层（`src-tauri/src/mcp/gemini.rs`、`mcp/grokbuild.rs`、`gemini_mcp.rs`）：确认 batch-1 之后是否还有调用方；若只剩"对 active 应用同步"的路径，随退役删除；若被红线文件引用，保留。
7. **不删**：`gemini_config.rs`、`grok_config.rs`、`proxy/**` 里的 Gemini/Grok 转换代码、`services/proxy.rs` 的接管分支、`services/provider/{live,mod}.rs` 里的 Gemini/Grok 分支（受保护测试在用）、`VisibleApps`/`ProxyTakeoverStatus` 字段、DB 行。
8. `tests/app_type_parse.rs` 里断言 `active()` 内容的用例按新列表更新（这是 batch-2 加的退役清单测试，不是路由测试）。

**前端**
- `config/appConfig.tsx`：`APP_IDS`、`DEFAULT_VISIBLE_APPS`、`PROXY_APP_IDS` 去掉 `gemini`、`grokbuild`；`AppId` 类型保留这两个字面量的话只为兼容老数据，UI 不再出现。
- 删：`forms/GeminiFormFields.tsx`、`GeminiConfigEditor.tsx`、`GeminiConfigSections.tsx`、`GeminiCommonConfigModal.tsx`、`GrokBuildProviderForm.tsx`、`config/geminiProviderPresets.ts`、`config/grokBuildProviderPresets.ts`(+test)、`utils/grokBuildConfig.ts`(+test) 及只服务它们的 hooks/工具；`ProviderForm.tsx` 中对应分支。
- `AppSwitcher`、`AppVisibilitySettings`、`DirectorySettings`（Gemini/Grok 目录行）、`ProxyTabContent` 的应用列表（经 `PROXY_APP_IDS` 自动收缩，红线文件本身不改）。
- i18n：两个应用专属文案。

**前置检查（执行者开工前跑一次，确认没有应用处于接管中）**：
```bash
sqlite3 -readonly ~/.cc-switch/cc-switch.db "SELECT app_type, live_takeover_active FROM proxy_config;"
```
gemini、grokbuild 必须都是 0（2026-10-12 实测为 0）。若为 1，先在旧版应用里关掉这两个应用的代理接管，再继续。

**验证**：门禁；`ProviderService` 层的 Gemini/GrokBuild 受保护测试照常通过；界面上任何位置都不再出现 Gemini/Grok。

---

### S2 余额/额度查询整体删除（取代 §4.3）

**后端删除**
- 整文件：`usage_script.rs`、`services/balance.rs`、`services/coding_plan.rs`、`services/subscription.rs`、`services/subscription_grok.rs`、`services/provider/usage.rs`、`commands/balance.rs`、`commands/coding_plan.rs`、`commands/subscription.rs`；`services/mod.rs`、`commands/mod.rs`、`lib.rs` 中的声明与注册。
- `commands/codex_oauth.rs` 的 `get_codex_oauth_quota`、`commands/xai_oauth.rs` 的 `get_xai_oauth_quota`、`query_xai_oauth_quota_for` 等额度命令/函数（**登录、账号管理、token 刷新相关全部保留**）。
- `commands/provider.rs`、`services/provider/mod.rs`：按第 2 节受控例外表删除。
- `provider.rs`：删 `UsageScript`、`UsageResult`/`UsageData`（确认无其他使用者）、`has_usage_script_enabled`、`resolve_usage_credentials`（若只服务额度），以及 `ProviderMeta.usage_script` 字段。已核实 `ProviderMeta` 没有 `deny_unknown_fields`，老数据里的 `usage_script` 会被忽略，受保护测试不引用它。
- `store.rs` 的 `usage_cache` 及其失效调用（`commands/sync_support.rs` 里的 `usage_cache.invalidate_all()` 一并删）。注意代理里出现的 `usage_cache` 字样是"提示词缓存 token"，与此无关，别误删。
- `tray.rs`：删 `format_usage_suffix` 及用量后缀、自动查询（约 314–345、962–1030 行一带）。
- deeplink（`deeplink/{mod,parser,provider}.rs`）：所有 `usage*` 参数**解析时忽略、不报错**，不再构造任何用量配置；`deeplink/tests.rs` 里断言用量配置被导入的用例改为断言"被忽略且导入成功"，在提交正文逐条列出；其余 provider 用例全部保留通过。
- `Cargo.toml`：删 `rquickjs` 两条（66、100 行）；删 `hmac`（实测只有 `coding_plan.rs` 使用，删前再 `rg 'hmac' src-tauri/src` 确认为空）。
- **不动**：`schema.rs:1213` 的 copilot 模板改名迁移（红线，操作的是原始 JSON，不依赖结构体）。

**前端删除**
- 整文件：`UsageScriptModal.tsx`、`UsageFooter.tsx`、`SubscriptionQuotaFooter.tsx`、`CopilotQuotaFooter.tsx`、`CodexOauthQuotaFooter.tsx`、`CodexOauthAccountQuota.tsx`、`XaiOauthQuotaFooter.tsx`、`config/codingPlanProviders.ts`、`hooks/useUsageCacheBridge.ts`、`lib/query/subscription.ts` 及 `types/subscription.ts` 等只服务额度的类型。
- `App.tsx`（`UsageScriptModal` 挂载与 `saveUsageScript`）、`ProviderCard.tsx`（额度条、自动查询）、`useProviderActions.ts`（`injectCodingPlanUsageScript`、`saveUsageScript`）、`DeepLinkImportDialog.tsx`（用量区块）、认证中心里的账号额度展示、`lib/api/usage.ts` 中额度相关封装、`config/constants.ts` 的 `TEMPLATE_TYPES`。
- i18n：`usageScript.*`、各额度条、`deeplink.usage*` 等 key。

**验证**：门禁；`rg -n 'rquickjs|usage_script|UsageScript|queryProviderUsage' src src-tauri/src` 只剩 `schema.rs` 迁移那一处和 deeplink 的"忽略参数"注释；Codex OAuth / Copilot / xAI 登录与切换正常。

---

### S3 用量面板删除

**必须保留的后端**（代理和维护任务在用）：
- `proxy/usage/logger.rs`（红线）依赖 `usage_stats.rs` 的 `find_model_pricing_row`、`is_placeholder_pricing_model`；`database/dao/usage_rollup.rs` 依赖 `effective_usage_log_filter`。这些函数及其测试**保留**。
- `model_pricing` 表与默认定价种子、`services/model_pricing.rs` 中被 logger / `run_post_import_sync` 用到的部分、每日维护（rollup、清理）、启动时的 `backfill_missing_usage_costs`。

**后端删除**
- `commands/usage.rs` 中面板专用命令：`get_usage_summary`、`get_usage_summary_by_app`、`get_usage_trends`、`get_provider_stats`、`get_model_stats`、`get_request_logs`、`get_request_detail`、定价增删改（`get_model_pricing`、`update_model_pricing`、`update_model_pricing_batch`、`delete_model_pricing`）、models.dev 同步配置三件套、`check_provider_limits`（前端已无调用）；`lib.rs` 注销。
- `services/usage_stats.rs`：删只服务上述命令的查询函数与其测试；保留上一条列出的函数。删完由 clippy 指出新死代码，逐个判断：非红线文件里的直接删，红线文件里的按第 2 节加属性。

**前端删除**
- `src/components/usage/` 整个目录，**先把 `ConnectivityCheckConfigPanel.tsx` 移到 `src/components/settings/`** 并改 `SettingsPage.tsx` 的 import。
- `SettingsPage.tsx` 的 "usage" 标签页；`settings.usageDashboardRefreshIntervalMs` 设置项（后端字段保留 `#[serde(default)]` 兼容或直接删，`AppSettings` 无 `deny_unknown_fields`）。
- `lib/api/usage.ts`、`lib/query/usage.ts`、`types/usage.ts` 中面板相关部分（文件若清空则删）；`hooks/useUsageEventBridge.ts`；`lib/modelsDevPricing.ts`、`lib/modelsDevAutoSync.ts` 及其启动调用。
- `package.json`：删 `recharts`（只有趋势图在用）。
- i18n：`usage.*` 中面板相关 key（`usage.title` 等若别处仍用则留）。

**验证**：门禁；开代理发几次请求后用 `sqlite3 -readonly ~/.cc-switch/cc-switch.db "SELECT COUNT(*) FROM proxy_request_logs"` 确认仍在记录；模型降级健康度面板照常有数据。

---

### S4 预设瘦身

1. `src/config/{claude,codex,claudeDesktop}ProviderPresets.ts`：只保留 `category` 为 `official`、`cn_official`、`cloud_provider` 的条目，删除 `aggregator`、`third_party` 全部条目。
2. 保留下来的条目：去掉 `isPartner`、推广文案 key、赞助相关字段；`websiteUrl` / `apiKeyUrl` 等链接**去掉推荐参数**（`aff`、`ref`、`from`、`ac`、`rc`、`ytag`、`code`、`source`、`utm_*`），只留干净地址。`endpointCandidates` 保留（测速功能在用）。
3. 删除合作伙伴推广的展示逻辑：`ProviderPresetSelector.tsx`、`ClaudeDesktopProviderForm.tsx`、`ProviderForm.tsx`、`ClaudeFormFields.tsx`、`CodexFormFields.tsx`、`forms/shared/ApiKeySection.tsx` 中的 partner 徽标/推广提示；`types.ts` 中对应字段；i18n `providerForm.partnerPromotion.*` 等。
4. 删除只为被删预设服务的测试：`config/jiekouProviderPresets.test.ts`、`config/ppioProviderPresets.test.ts` 等。
5. 图标：`src/icons/extracted/`（101 个）只保留被剩余预设和官方条目引用的图标，以及 `IconPicker` 需要的通用图标；`src/icons/extracted/index.ts` 同步。删前对每个图标名 `rg` 确认。
6. `userAgentPresets.ts`、`codexTemplates.ts`：只删专属于被删中转站的条目。

**验证**：门禁；`rg -nE '\?(aff|ref|from|ac|ytag|code|utm_[a-z]+)=' src/config` 为空；添加供应商时预设列表只剩官方厂商 + "自定义"。

---

### S5 自动更新与上游链接

1. 删 updater：`Cargo.toml` 的 `tauri-plugin-updater`、`lib.rs:503` 插件注册、`capabilities/default.json` 的 `updater:default`、`package.json` 的 `@tauri-apps/plugin-updater`；`tauri.conf.json` 删 `plugins.updater`，`bundle.createUpdaterArtifacts` 改为 `false`（否则本地打包会要求上游的签名私钥）。
2. 删命令 `check_for_updates`、`check_app_update_available`、`install_update_and_restart` 及注册；前端删 `contexts/UpdateContext.tsx`、`components/UpdateBadge.tsx`、`lib/updater.ts`、`main.tsx` 的 `UpdateProvider`、`App.tsx` 中更新徽标、`AboutSection.tsx` 的检查更新/更新日志/官网/GitHub 区块。
3. `DatabaseUpgrade.tsx`（数据库版本高于程序时的界面）：删"更新应用"按钮和上游 Releases 链接，改为提示"数据库版本高于本程序，可能被其他版本打开过。请退出后从 `~/.cc-switch/backups/` 恢复迁移前备份"。`@tauri-apps/plugin-process` 若仍被 `main.tsx` 用于其他用途则保留。
4. 上游链接：`tray.rs:841` 托盘的 ccswitch.io 菜单项删除；`components/proxy/RoutingActivationBrand.tsx:88` 的 ccswitch.io 链接按第 2 节受控例外处理，在提交正文列出。
5. 版本号：`package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml` 统一改为 `3.91.0`，`cargo check` 更新 `Cargo.lock`。
6. `.github/workflows/`：删 `release.yml`、`sync-r2.yml`、`claude.yml`、`labeler.yml`、`stale.yml`、`wsl2-nightly.yml`（都依赖上游基础设施/密钥）；`ci.yml` 保留。
7. `LICENSE` 原样保留（MIT 要求）。

**验证**：门禁；`rg -n 'farion1231|ccswitch\.io' src src-tauri/src src-tauri/*.json` 只剩代码注释里的 issue 链接。

---

### S6 只保留简体中文与英文

- 删 `src/i18n/locales/ja.json`、`zh-TW.json`；`src/i18n/index.ts` 的资源注册；`LanguageSettings.tsx` 两个选项；`types.ts` 的 `language` 联合类型。
- 后端：`settings.rs` 语言白名单改为 `en`、`zh`（老 settings 里的 `ja`/`zh-TW` 被归一为空 → 走系统语言检测）；`tray.rs` 删 ja/zh-TW 文案分支，繁中/日文系统落到 `zh`/`en`。
- 第 3 节 i18n 一致性脚本改为只比 `en`、`zh`。

---

### S7 死代码与无用依赖

实测（`a68e4355`）没有任何 import 的前端文件：`components/common/ListItemRow.tsx`、`components/ui/scroll-area.tsx`、`hooks/useDebouncedValue.ts`、`hooks/useSessionSearch.ts`（batch-1 会话管理器遗留）、`utils/tomlUtils.ts`；只被测试引用的：`components/common/AppToggleGroup.tsx`、`lib/utils/sequentialBulkAction.ts`、`lib/version.ts`（连同其测试删）。另删 `components/agents/AgentsPanel.tsx` 与 `App.tsx` 的 `"agents"` 视图（没有任何入口能进入）及 `agents.*` i18n。

`package.json` 无人使用的依赖：`@codemirror/lang-markdown`、`@tanstack/react-virtual`、`flexsearch`（随 `useSessionSearch` 删）、`@radix-ui/react-scroll-area`（随 `scroll-area.tsx` 删）。删后 `pnpm install` 更新 lockfile。

S1–S6 做完后再跑一次附录 A 的死文件扫描，把新出现的一并清掉。

---

### S8 收尾

1. **i18n 孤儿 key**：用 v3 附录 A 的脚本，对 `main` 和 HEAD 各跑一次取差集，删掉本轮新造成的孤儿 key（只比 `en`、`zh`）；`main` 上原本就存在的约 270 个上游遗留 key 不管。
2. 正反 invoke 扫描：反向扫描结果应比开工前少，不得新增。
3. `CHANGELOG.md` `[Unreleased]`：用一段话列出极简版移除的全部功能（batch-1/2/3 + 本文 S1–S7），个人自用不必写细节。
4. `README*.md`：只留 `README.md`（中文或英文二选一），写清"个人自用极简版：只保留模型路由与模型降级"；删 `README_JA.md`、`README_DE.md` 等。
5. `docs/`：删上游用户手册 `docs/user-manual/`、`docs/release-notes/`、`docs/pi-*.md`；保留 `trim-*.md` 方案文档与 `claude-desktop-routing-plan.md`。

---

### S9 出包与安装（个人自用）

**合并到本地 main**（不推送任何远端，**绝不 `git push origin`**——`origin` 是上游 farion1231/cc-switch）：
```bash
git checkout main
git merge --ff-only trim/batch-3-power-features
```
本地 `main` 目前跟踪上游 `origin/main`（上游已领先 483 个提交），之后**不要在 main 上 `git pull`**。如需云端备份，另建自己的私有仓库加为 `fork` remote 再推。

**备份**（冒烟和安装都会改写真实配置）：
```bash
STAMP=$(date +%Y%m%d-%H%M%S)
mkdir -p ~/cc-switch-backup-$STAMP
cp -a ~/.cc-switch ~/.claude ~/.codex ~/cc-switch-backup-$STAMP/ 2>/dev/null
cp -a "/Applications/CC Switch.app" ~/cc-switch-backup-$STAMP/ 2>/dev/null
```

**打包**：
```bash
pnpm install
pnpm build
```
产物在 `src-tauri/target/release/bundle/macos/CC Switch.app`（及 `dmg/`）。S5 关掉了 updater 产物，不需要任何签名私钥；本机打出的包供本机使用不涉及公证。

**安装**：退出正在运行的 CC Switch（含托盘）→ 用新的 `CC Switch.app` 替换 `/Applications/CC Switch.app` → 启动。identifier 和数据目录不变，直接沿用现有 `~/.cc-switch`（schema v19，无需迁移）。

**冒烟（安装后在真实数据上逐项确认）**：
1. 启动不崩、无报错；列表里有 Claude 2 个、Claude Desktop 1 个、Codex 3 个供应商；Gemini、Hermes 供应商不出现；`~/.gemini` 修改时间不变。
2. Claude：开代理 → 故障转移队列 → 让一家失败，观察切到另一家。
3. Codex：现有降级链（glm-5.4 → glm-5.6 → deepseek-v4-flash）生效，健康度面板有数据。
4. Codex 官方订阅登录 → 切第三方 → 切回官方，订阅仍可用，`~/.codex/auth.json` 未被污染。
5. Claude Desktop 路由开关正常。
6. `ccswitch://` 导入一个 Claude/Codex 供应商成功；带 `usage*` 参数的链接也能导入且不报错；`app=gemini` 的链接提示"已退役"。
7. 卡片上的连通性检查按钮可用，配置面板在"设置 → 高级"。
8. 供应商表单里的端点测速面板可用。
9. 本地导出 → 导入一次；备份列表可用。
10. 在导出了 `ANTHROPIC_BASE_URL` 的终端启动（或 `pnpm dev`），出现**一条**只读冲突横幅。
11. 设置里没有"用量"标签、没有检查更新；语言只有中/英；关于页没有上游链接；托盘没有 Gemini/Grok、没有用量后缀、没有官网菜单。

---

## 5. 注意事项（给仓库主人）

- **在新包装好之前，不要点当前 3.90.0 里的任何"更新"提示**：它会把应用更新成上游 4.0.9。上游的数据库 v18/v19 与本 fork 编号相同但含义不同，打开本机数据库会出错。
- `/Applications/CC Switch 3.16.5.app.bak` 是上游旧版，不要再运行它（它会因为数据库版本过新拒绝启动；不会损坏数据，但没有意义）。
- 以后若要从上游拿修复：只按需 cherry-pick 与路由相关的提交（如 `fix(proxy)`、`fix(codex)`），每次跑全套门禁；不做整体合并。

## 6. Definition of Done

- [ ] S1–S8 各一个提交，门禁全部实跑通过，正文完整
- [ ] 红线 diff 只含第 2 节列出的改动
- [ ] `rg` 检查：无 `rquickjs`、无推荐码参数、无 `farion1231` / `ccswitch.io`（注释除外）、无 updater
- [ ] 死文件扫描、正反 invoke 扫描、i18n（en/zh）一致性干净
- [ ] S9 本地 main 快进合并，未向 `origin` 推送
- [ ] 打包成功，安装后冒烟 1–11 全过并留记录

---

## 附录 A：前端死文件扫描脚本

保存为 `dead_modules.mjs`，用法 `node dead_modules.mjs <仓库根目录>`。判断依据：文件路径（`@/…` 别名或相对路径）以字符串形式出现在任何其他源文件中即视为被引用；结果为候选，删前人工确认。

```js
import fs from "node:fs";
import path from "node:path";
const root = process.argv[2];
const files = [];
const walk = (d) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const f = path.join(d, e.name); if (e.isDirectory()) walk(f); else if (/\.(ts|tsx)$/.test(e.name) && !/\.test\.|\.d\.ts$/.test(e.name)) files.push(f); } };
walk(path.join(root, "src"));
const all = [];
const walk2 = (d) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const f = path.join(d, e.name); if (e.isDirectory()) walk2(f); else if (/\.(ts|tsx)$/.test(e.name)) all.push([f, fs.readFileSync(f, "utf8")]); } };
walk2(path.join(root, "src"));
if (fs.existsSync(path.join(root, "tests"))) walk2(path.join(root, "tests"));
const dead = [], testOnly = [];
for (const f of files) {
  const rel = path.relative(root, f);
  if (rel === "src/main.tsx") continue;
  const alias = rel.replace(/\.(ts|tsx)$/, "").replace(/^src\//, "@/").replace(/\/index$/, "");
  let prod = false, test = false;
  for (const [g, s] of all) {
    if (g === f) continue;
    let r = path.relative(path.dirname(g), f).replace(/\.(ts|tsx)$/, "").replace(/\/index$/, "");
    if (!r.startsWith(".")) r = "./" + r;
    if ([alias, r].some((c) => s.includes(`"${c}"`) || s.includes(`'${c}'`))) {
      if (/\/tests\/|\.test\./.test(g)) test = true; else prod = true;
    }
  }
  if (!prod) (test ? testOnly : dead).push(rel);
}
console.log("DEAD:\n " + dead.join("\n "));
console.log("TEST-ONLY:\n " + testOnly.join("\n "));
```
