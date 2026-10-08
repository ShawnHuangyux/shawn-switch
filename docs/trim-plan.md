# cc-switch 精简计划（给执行者）

> 作者：规划阶段产出，2026-09-22；**2026-10-08 修订**：第 8 节四个待定项已由仓库主人拍板**全部砍掉**（OpenCode 整体、会话日志用量导入、Universal Provider、云同步），相关章节已改为确定方案，并补充了核实过的代码边界。
> 执行者请按批次推进，每批单独分支 + 单独 PR，批与批之间跑完整验证。
> 产品定位：本 fork 面向**多供应商重度使用者**（同时挂多个中转站 / 官方号，受按模型额度与限速约束）。
> 取舍准绳：模型路由（本地代理 + 故障转移 + 模型降级 + 熔断健康度）是核心卖点，**只加强不削弱**；单供应商便利功能、与路由无关的"管理台"类功能优先砍。

---

## 0. 开工前必须做

1. **工作区有大量未提交改动**（模型降级 v19 全局阶梯、`ModelFallbackLadderEditor`、`ModelFallbackOptIn`、`ModuleVisibilitySettings` 等 69 个文件；另有 worktree `.claude/worktrees/quirky-margulis-be27c9` 里未提交的 Codex 凭据改动，与主工作区同改 `codex_config.rs`）。开工前让仓库主人先把这批改动提交到 `main`、并决定 worktree 那份改动合并还是丢弃，**不要在脏工作区上开砍**，否则无法区分"砍功能"和"路由改动"。
2. 每批从最新 `main` 拉分支：`trim/batch-1-...`。
3. 记录基线：先跑一次下面第 6 节的全部验证命令，保存输出，之后每批对比。

## 1. 红线：绝对不能动的代码

以下文件/目录的**逻辑**不许改。允许的唯一改动是：删除对被砍模块的 `use` / 调用后，编译器要求的机械性清理（且必须在 PR 描述中逐条列出）。

| 范围 | 说明 |
|---|---|
| `src-tauri/src/proxy/**` 全部 | 转发、各协议 transform/streaming、`model_fallback.rs`、`circuit_breaker.rs`、`provider_router.rs`、`failover_switch.rs`、各 rectifier、`usage/logger.rs` |
| `src-tauri/src/services/proxy.rs` | 代理服务编排（1 万行，不许"顺手重构"） |
| `src-tauri/src/services/provider/**` | 供应商切换、live 写入 |
| `src-tauri/src/commands/{proxy,failover,provider,global_proxy}.rs` | |
| `src-tauri/src/database/schema.rs`、`migration.rs`、`dao/proxy.rs`、`model_route_health` 相关 | **不删表、不改迁移、不为了删功能而升 schema 版本**。被砍功能的表（`skills`、`mcp_servers`、`profiles`、`session_log_sync` 等）原样保留，只是不再有 UI/命令访问。原因：老用户升级时迁移链必须完整，降级回上游也不能炸 |
| `src-tauri/src/codex_config.rs`、`commands/auth.rs`、Codex OAuth / xAI OAuth / Copilot 认证 | Codex 订阅登录语义有专门约束（`auth.json` 不可被污染、保留自动重接管），不要碰 |
| `src-tauri/src/model_capabilities.rs` | 代理请求修正在用 |
| `src/components/proxy/**`、`src/components/providers/ModelFallbackHealth.tsx`、`ProviderHealthBadge.tsx`、`FailoverPriorityBadge.tsx`、`forms/ModelFallbackOptIn.tsx`、`forms/modelFallbackHelpers.ts` | 路由相关 UI |
| `src/components/settings/ProxyTabContent.tsx`、`RectifierConfigPanel.tsx`、`GlobalProxySettings.tsx` | 代理设置页 |
| `src/components/usage/**`（请求日志、按供应商/模型统计） | 这是多供应商用户观察路由效果的唯一窗口，保留 |
| 供应商类 deeplink（`ccswitch://` 导入 provider） | 中转站"一键导入"依赖它，普通用户高频 |

已核实：`proxy/` 对下文所有待砍模块**没有代码依赖**（grep 命中的只有注释），所以按下文顺序砍不会牵动路由。若执行中发现任何路由文件报编译错误，**停下来问**，不要改路由去迁就。

### 1.1 红线内的受控例外（2026-10-08 新增，仅限下列条目）

四个待定项全砍后，有几处被砍功能的代码**物理上就写在红线文件里**，不动就砍不干净。以下改动**允许**，但每一处都必须在 PR 描述中逐条列出（文件 + 行号 + 删了什么），且不得顺带改任何路由逻辑：

| 红线文件 | 允许的改动 | 所属批次 |
|---|---|---|
| `services/provider/mod.rs` 约 6677–6775 行 | 删除 `list_universal` / `get_universal` / `upsert_universal` / `delete_universal` / `sync_universal_to_apps` 等 Universal Provider 方法 | 第三批 4.5 |
| `services/provider/mod.rs`、`services/provider/live.rs`、`services/provider/pi.rs` | 删除 OpenCode / OpenClaw / Hermes / Pi 的 `match` 分支和导入/写入函数，改为统一的"退役应用"处理（见 3.1）；`AppType::all()` 循环改用 `AppType::active()` | 第二批 |
| `lib.rs` 约 1283–1310 行 | 删除会话日志同步任务，但**必须保留**其中的 `db.backfill_missing_usage_costs()` 启动回填（见 4.8） | 第三批 4.8 |
| `lib.rs` 约 1141–1150 行、`database/mod.rs` 约 88–89 行 | 删除 WebDAV/S3 自动同步 worker 启动和 `notify_db_changed` 钩子 | 第三批 4.2 |

**不允许**动的（即使里面出现了被砍功能的字样）：
- `proxy/**` 内所有 `AppType::OpenCode` / `OpenClaw` / `Hermes` 分支（`proxy/providers/mod.rs:210,266`、`proxy/model_fallback.rs:711` 的测试断言）——因此 `AppType` 枚举变体**必须保留**。
- `proxy/providers/codex.rs` 里的 `opencode.ai` 平台判断和测试夹具——那是 **OpenCode Zen/Go 这个供应商（中转站）**，不是 OpenCode 这个应用，Codex/Claude 用户在用，**与本次砍 OpenCode 应用无关**。
- `proxy/usage/parser.rs` 的 `SESSION_REQUEST_ID_PREFIX` / `dedup_scope_for_app`——历史数据去重仍要用。
- `services/proxy.rs` 中 `opencode_enabled = false`、`session_usage_grokbuild` 的注释等残留字样，原样留着。
- `ProxyTakeoverStatus.opencode`、`VisibleApps.opencode/hermes` 等**结构体字段保留**（`tests/provider_service.rs` 等受保护测试在构造它们，且老 settings.json 要能反序列化）；只是前端不再展示。

---

## 2. 第一批：纯外围管理台（风险最低，收益最大）

这些功能在当前 fork 里已经默认隐藏（`DEFAULT_VISIBLE_MODULES` 里 skills/mcp/prompts/sessions 均为 `false`），说明普通用户根本看不到，直接删掉入口和实现。

### 2.1 Skills 管理（技能市场 / 安装 / 同步）
- 后端：`services/skill.rs`（~6000 行）、`commands/skill.rs`、`database/dao/skills.rs` 的调用方、`deeplink/skill.rs`
- 前端：`src/components/skills/**`、`src/components/deeplink/SkillConfirmation.tsx`、`settings/SkillStorageLocationSettings.tsx`、`settings/SkillSyncMethodSettings.tsx`、App.tsx 中 `skills` / `skillsDiscovery` 视图与按钮
- 注意：启动时的 skills 迁移（`get_skills_migration_result`、`init_status.rs`）一并移除调用，但**表保留**
- 设置字段 `skillStorageLocation` / `skillSyncMethod`：从类型和 UI 删掉，后端反序列化保持 `#[serde(default)]` 容忍旧字段，不要让老 settings.json 解析失败

### 2.2 MCP 管理
- 后端：`src-tauri/src/mcp/**`、`services/mcp.rs`、`commands/mcp.rs`、`claude_mcp.rs`、`gemini_mcp.rs`、`deeplink/mcp.rs`
- 前端：`src/components/mcp/**`、`deeplink/McpConfirmation.tsx`、App.tsx `mcp` 视图
- 风险点：`services/provider/live.rs` 或切换流程里若有"切换时同步 MCP"的调用，删调用即可，不改切换逻辑本身

### 2.3 Prompts 管理
- 后端：`services/prompt.rs`、`commands/prompt.rs`、`prompt.rs`、`prompt_files.rs`、`deeplink/prompt.rs`
- 前端：`src/components/prompts/**`、`deeplink/PromptConfirmation.tsx`、App.tsx `prompts` 视图

### 2.4 会话管理器（Sessions）+ 从供应商打开终端
- 后端：`src-tauri/src/session_manager/**`、`commands/session_manager.rs`、`commands/misc.rs` 中 `open_provider_terminal`（约 900 行，含各平台终端适配）、`codex_state_db.rs`（仅会话管理器在用，删前再 grep 确认）
- 前端：`src/components/sessions/**`、`settings/TerminalSettings.tsx`、App.tsx `sessions` 视图、供应商卡片上"在终端打开"的按钮
- 根目录 `session-manager.md` 一并删除

### 2.5 Profiles（项目快照：供应商+MCP+Skills+Prompt 打包切换）
- 它的价值建立在 MCP/Skills/Prompt 之上，2.1–2.3 砍掉后只剩"批量切供应商"，失去意义
- 后端：`services/profile.rs`、`commands/profile.rs`、`tray.rs` 中 profile 菜单
- 前端：`src/components/profiles/**`、App.tsx `ProfileSwitcher`、设置字段 `showProfileSwitcher`

### 2.6 模块可见性设置
- 2.1–2.5 砍完后 `MODULE_IDS` 只剩 `workspace`（且第二批也会砍），删除 `settings/ModuleVisibilitySettings.tsx`、`VisibleModules` 类型、`DEFAULT_VISIBLE_MODULES`、App.tsx 中 `hiddenModuleViews` 逻辑
- 注意：`ModuleVisibilitySettings.tsx` 是未提交新文件，等 0.1 提交后再删

### 2.7 deeplink 瘦身
- 保留 `deeplink/provider.rs`、`parser.rs` 的 provider 分支、`DeepLinkImportDialog.tsx` 的 provider 流程
- 删 mcp / prompt / skill 分支（随 2.1–2.3）
- `deeplink/tests.rs` 删对应用例，provider 用例必须全部保留并通过

**第一批预计删除：Rust ~1.5 万行，TS ~9000 行。**

---

## 3. 第二批：与路由无关的"非代理应用"（已拍板：4 个全砍）

当前支持 9 个应用。代理/故障转移只覆盖 `claude`、`codex`、`gemini`、`grokbuild`（`PROXY_APP_IDS`），模型降级只覆盖 `claude`、`codex`、`grokbuild`。其余 4 个 `ADDITIVE_APP_IDS`（opencode / openclaw / hermes / pi）只是写配置文件，**完全吃不到本 fork 的核心卖点**，但每个都带一整套专属表单和面板。

| 应用 | 专属负担 | 建议 |
|---|---|---|
| **OpenClaw** | `openclaw_config.rs`、`commands/openclaw.rs`、`components/openclaw/**`（Env/Tools/Agents 三个面板）、`commands/workspace.rs` + `components/workspace/**`（工作区文件/每日记忆，只服务 OpenClaw）、`OpenClawFormFields` | **砍** |
| **Hermes** | `hermes_config.rs`、`commands/hermes.rs`、`components/hermes/HermesMemoryPanel.tsx`、`HermesFormFields` | **砍** |
| **Pi** | `pi_config/**`、`commands/pi.rs`、`services/pi_state.rs`、`services/pi_prompt_files.rs`、`services/provider/pi.rs`、`PiProviderForm` | **砍** |
| **OpenCode** + OMO | `opencode_config.rs`、`services/omo.rs`（~1700 行，oh-my-opencode 配置编辑）、`commands/omo.rs`、`commands/model_fetch.rs` 中 `get_opencode_models`（调用 `opencode models` CLI）、`services/stream_check.rs` 的 OpenCode 分支、`OpenCodeFormFields`、`OmoFormFields`、OpenCode 供应商预设 | **砍（整体，2026-10-08 拍板）** |
| Claude Desktop | 有 `ClaudeDesktopRouteToggle` 接入代理 | **保留** |
| Gemini | 在代理里 | **保留** |

结果：**4 个 additive 应用全部退役**，剩 Claude / Claude Desktop / Codex / Gemini / Grok Build 5 个应用，全部是"切换模式"。

### 3.1 退役应用的统一处理方式（先做这一步，再删具体模块）

因为 `proxy/**` 在用 `AppType::OpenCode/OpenClaw/Hermes`（见 1.1），**枚举变体保留**，改为"退役"状态：

1. `app_config.rs`（非红线）：
   - 新增 `AppType::is_retired()`，返回 OpenCode / OpenClaw / Hermes / Pi。现有 `is_additive_mode()` 的判定集合与之完全相同，可以让它直接复用 `is_retired()`，或者删掉并把调用点改成 `is_retired()`，二选一，PR 里说明
   - 新增 `AppType::active()` 迭代器，只返回 5 个在用应用；`AppType::all()` 保留（迁移、反序列化、测试仍需要全集）
   - `FromStr` / serde **继续接受**这 4 个字符串，不能报错——老 DB、老 settings.json、老 deeplink 里都有
2. 所有"对每个应用做一遍"的循环（`lib.rs:743`、`lib.rs:2040`、`services/provider/live.rs:1523/1550` 等）改用 `active()`。**启动时绝不能再去读写 `~/.config/opencode`、`~/.openclaw`、Hermes、Pi 的配置文件**
3. 命令层入口（`commands/provider.rs` 等接收 `app` 参数的命令）对退役应用统一返回明确错误（如 `AppError` 的 "app retired" 本地化消息），不 panic
4. 红线文件里的退役应用 `match` 分支：删掉对已删除模块的调用；若分支必须存在（穷尽匹配），写成 `unreachable` 以外的安全返回（空列表 / `Ok(())` / 上一步那个错误），**不要用 `unreachable!()` / `panic!`**——老数据可能触达
5. 先写测试再删：
   - DB 里放 `app_type` 为 `opencode` / `openclaw` / `hermes` / `pi` 的 provider 行各一条，启动不崩、`get_providers` 对 5 个在用应用正常、退役应用不出现在任何列表
   - 老 settings.json（含 `opencodeConfigDir`、`currentProviderOpencode`、`visibleApps.opencode` 等字段）能正常加载
   - deeplink 导入 `app=opencode` / `hermes` 等链接时返回"不支持"提示，不崩

### 3.2 执行要点

- 前端 `AppId` 联合类型、`APP_IDS`、`DEFAULT_VISIBLE_APPS`、`SKILLS_APP_IDS`、`ADDITIVE_APP_IDS` 同步收缩；`ADDITIVE_APP_IDS` 及前端所有 "additive 模式" 分支整体删除（已无应用使用）
- **数据库里这些 app 的 provider 行不要删**，**表不改**，不升 schema 版本
- `settings.rs` 中 `opencode_config_dir`、`current_provider_opencode` 及 OpenClaw/Hermes/Pi 的对应字段：保留 `#[serde(default)]` 兼容反序列化，但前端类型与目录设置 UI 中删掉
- **界面上不得残留任何这 4 个应用的入口**（之前只对 Hermes 这么要求，现在 4 个都一样）：应用切换器、`AppVisibilitySettings`、托盘菜单、目录设置、供应商预设（`src/config/*ProviderPresets.ts` 中这 4 个应用的文件）、各自 FormFields / 面板、i18n 文案
- **不要误删 OpenCode Zen / OpenCode Go 这个供应商预设**：它是 Claude / Codex 应用下的一个中转站预设（`opencode.ai`），和 OpenCode 这个应用是两回事。判断标准：预设文件属于哪个应用，而不是名字里有没有 opencode
- `services/stream_check.rs`、`services/usage_stats.rs` 中这 4 个应用的分支删除；`usage_stats.rs` 中按 `data_source` 显示 `OpenCode (Session)` 等历史标签的 SQL **保留**（历史数据还在，见 4.8）
- `services/session_usage_pi.rs`、`services/session_usage_opencode.rs`、`session_manager/providers/opencode.rs` 随本批删除（会话管理器已在第一批整体删除的话，后者自然已不存在）
- `mcp/opencode.rs`、`mcp/hermes.rs` 随第一批 MCP 整体删除
- 依赖清理：`json-five`（仅 OpenClaw + OMO 用）可删；`json5` 删前 grep `services/provider/mod.rs`，若只剩 OpenCode/OpenClaw/Pi 导入在用则删；`serde_yaml` 在 Hermes + MCP + Skills 都删后可删
- 设置里 `AppVisibilitySettings` 保留（剩 5 个应用仍需开关）
- `tests/hermes_roundtrip.rs` 删除；`tests/app_type_parse.rs` 保留并补"退役应用字符串仍可解析"的断言

**第二批预计删除：Rust ~1 万行，TS ~7000 行（含 OpenCode/OMO）。**

---

## 4. 第三批：复杂且低频的产品功能

### 4.1 CLI 工具安装/升级器 —— 砍
- `commands/misc.rs` 中 `get_tool_versions` / `run_tool_lifecycle_action` / `probe_tool_installations` 及其辅助（约第 153–3690 行，~3400 行，含各平台包管理器探测）
- `services/env_checker.rs`、`services/env_manager.rs`、`commands/env.rs`、`components/env/EnvWarningBanner.tsx`、`settings/ToolInstallRow.tsx`、`settings/ToolUpgradeConfirmDialog.tsx`
- 替代：About 页只保留"检测到的版本号"只读展示（如果实现成本低；否则整块删除，用户自己用 npm 升级）
- 注意 `env_manager` 的"删除冲突环境变量"功能：确认它不是在修复 `ANTHROPIC_BASE_URL` 冲突导致代理不生效的问题。若是，**保留冲突检测横幅**（只提示不修改），只砍自动删除/备份/还原

### 4.2 云同步（WebDAV + S3）—— 砍
- `services/webdav*.rs`、`services/webdav_sync/**`、`services/s3*.rs`、`services/sync_protocol.rs`、`commands/webdav_sync.rs`、`commands/s3_sync.rs`、`commands/sync_support.rs`、`settings/WebdavSyncSection.tsx`，设置页 advanced 中 `cloudSync` 项
- `lib.rs` 启动时的自动同步 worker（约 1141–1150 行 `webdav_auto_sync::start_worker` / `s3_auto_sync::start_worker`）和 `lib.rs` 约 1509 起的 `webdav_*` / `s3_*` 命令注册一并移除
- `database/mod.rs` 约 88–89 行的 `webdav_auto_sync::notify_db_changed` / `s3_auto_sync::notify_db_changed` 钩子删除（这是 DB 写入时触发同步的回调，删掉不影响写入本身）
- `settings.rs` 中 `WebDavSyncSettings` / `S3SyncSettings` 及 `last_sync_at` 等字段：前端类型和 UI 删掉；后端保留 `#[serde(default)]` 兼容反序列化（或改成忽略未知字段），**老 settings.json 带这些字段必须能正常加载**；用户存过的 WebDAV 密码 / S3 密钥不需要迁移，但也不要主动写回
- 前端还有零散引用要清：`src/App.tsx`、`src/types.ts`、`FirstRunNoticeDialog.tsx`、`SettingsPage.tsx`、`hooks/useSettings.ts`、`lib/api/settings.ts`、`ProviderForm.tsx`、`UsageScriptModal.tsx`（grep `webdav|cloudSync|s3Sync|S3Sync`）
- 依赖：`hmac` **保留**（`services/coding_plan.rs` 在用）；`sha2` 保留（proxy 在用）；`zip` 在 Skills（第一批）和 `webdav_sync/archive.rs` 都删后可删；删前一律 grep
- 保留：本地**导入/导出**（`ImportExportSection`）和**本地备份**（`BackupListSection`、`database/backup.rs`）——换机器靠导出/导入足够。`commands/import_export.rs` 里与云同步共享的序列化代码若有，只删云同步调用，导出格式不变（老导出文件必须能导入）

### 4.3 自定义用量脚本 —— 砍
- `usage_script.rs`（在沙箱里跑用户写的 JS 查余额）、`UsageScriptModal.tsx`、`UsageFooter.tsx` 中脚本分支、deeplink 中的 usageScript 字段解析（解析时忽略该字段，不要报错）
- 保留：内置的余额/额度查询（`services/balance.rs` DeepSeek/SiliconFlow/OpenRouter 等，`coding_plan.rs` Kimi/GLM/MiniMax，`subscription.rs` 官方订阅额度，各 `*QuotaFooter.tsx`）——**多供应商用户靠它判断哪家还有额度，这是贴合定位的功能**
- `usage_script` DB 列保留

### 4.4 端点测速 —— 砍
- `services/speedtest.rs`（只在 `services/mod.rs` 注册）、`forms/EndpointSpeedTest.tsx`
- 路由有自己的健康度和熔断，手动测速是冗余的

### 4.5 Universal Provider（跨应用共享供应商）—— 砍（2026-10-08 拍板）
- 理由：概念重、与"每个应用独立一套供应商 + 全局降级阶梯"的心智冲突
- **已核实路由层不读取它**：`proxy/**`、`services/proxy.rs` 无任何引用。它的工作方式是"同步"——把一条 universal 记录展开成各应用下的普通供应商（id 形如 `universal-claude-<id>` / `universal-codex-<id>` / `universal-gemini-<id>`，见 `provider.rs` 约 898/963/998 行），路由读的是这些普通供应商
- **用户已同步出去的子供应商必须原样保留**，砍完后它们就是普通供应商，照常可编辑、切换、参与故障转移。不要写任何"清理 `universal-*` 供应商"的迁移
- 后端删除：
  - `services/provider/mod.rs` 约 6677–6775 行的 universal 方法（红线受控例外，见 1.1）
  - `commands/provider.rs` 约 881 行起的 `emit_universal_provider_synced`、`get_universal_providers`、`get_universal_provider`、`upsert_universal_provider`、`delete_universal_provider`、同步命令（红线文件，但这些是独立命令函数，整段删除属机械清理，PR 中列出）
  - `lib.rs` 中对应命令注册
  - `provider.rs` 中 `UniversalProvider` 结构体、`to_claude_provider` / `to_codex_provider` / `to_gemini_provider` 及其单测（约 1429 行起）
  - `database/dao/universal_providers.rs` 及 `dao/mod.rs` 中的注册；`universal_providers` **表保留**
- 前端删除：`src/components/universal/**`、`src/config/universalProviderPresets.ts`、`AddProviderDialog.tsx` / `ProviderPresetSelector.tsx` / `ProviderForm.tsx` 中的 universal 入口、App.tsx `universal` 视图、`lib/api/providers.ts` 中对应封装、`universal-provider-synced` 事件监听、i18n key
- 测试：补一条"DB 中存在 `universal_providers` 行和 `universal-claude-x` 子供应商时，启动正常、子供应商正常显示和切换"

### 4.6 Claude 插件配置（`claude_plugin.rs` / `commands/plugin.rs`）—— 先查再定
- 131 行，写 `~/.claude/config.json`。执行者先确认它做什么：如果是让 Claude Code 跳过登录/信任第三方 API 的必要写入，**保留**；如果是独立的插件开关 UI，砍

### 4.7 Codex 历史会话归桶迁移（`codex_history_migration.rs`）
- 一次性迁移工具。**本批不砍**，等至少一个大版本后、确认用户都已迁移完再删（涉及用户历史数据，还原入口要留着）

### 4.8 会话日志用量导入（`services/session_usage*.rs`，~7800 行）—— 砍（2026-10-08 拍板）
- 作用：代理关闭时从各 CLI 本地会话日志反推用量。决定：本 fork 默认用户开代理，用量以代理的 `proxy_request_logs` 为准
- **已知且接受的能力损失**（写进 CHANGELOG / README）：以下流量今后不再出现在用量面板——
  - 代理关闭时的所有请求
  - **Codex 官方订阅**的请求（官方订阅不走代理，此前只能靠会话日志导入统计）
  - **Grok Build 官方 OAuth** 的请求（同上，见 `services/proxy.rs` 约 1986 行注释）
- 后端删除：
  - `services/session_usage.rs`、`session_usage_codex.rs`、`session_usage_gemini.rs`、`session_usage_grokbuild.rs`（`_opencode` / `_pi` 已随第二批删除）及 `services/mod.rs` 注册
  - `commands/usage.rs` 约 251–300 行的 `sync_session_usage`、Codex 单独同步命令、数据来源汇总命令（`get_data_source_breakdown` 的调用方）；`lib.rs` 中对应注册（约 1620 行）
  - `lib.rs` 约 1283–1310 行每 60 秒一次的会话同步任务——**注意：该任务里顺带执行了 `db.backfill_missing_usage_costs()` 启动回填，这个回填必须保留**，挪成一个独立的启动时一次性任务（`spawn_blocking`）。这是红线受控例外，见 1.1
- **保留**：
  - `session_log_sync` / `session_usage_dedup` 表（`database/backup.rs` 约 93–105 行的表清单、导入导出中对这两张表的处理也原样保留，保证老备份能还原）
  - `proxy_request_logs` 中 `data_source` 为 `session_log` / `codex_session` / `gemini_session` / `opencode_session` 等的**历史行**——不删，用量面板照常显示
  - `services/usage_stats.rs` 中按 `data_source` 过滤 / 去重 / 打标签（如 `OpenCode (Session)`）的 SQL，这是历史数据正确显示所需；只删其中直接调用 `session_usage::` 模块的测试（约 3593 行），或把该测试改为不依赖已删模块
  - `proxy/usage/parser.rs` 的 `SESSION_REQUEST_ID_PREFIX` / `dedup_scope_for_app`（红线，原样）
- 前端删除：`lib/api/usage.ts` 中 `syncSessionUsage` 等封装（约 203 行）、`types/usage.ts` 中对应类型、用量面板里"同步会话日志"按钮和"数据来源分布"展示（如有）、i18n key

**第三批预计删除：Rust ~2.2 万行（含 4.2 / 4.5 / 4.8），TS ~4000 行。**

---

## 5. 明确保留（不要误砍）

- 供应商增删改、预设选择器、切换、托盘快速切换
- 本地代理、故障转移队列、自动故障转移配置、全局模型降级阶梯、熔断健康度展示、整流器（rectifier）、全局出站代理
- 用量面板（请求日志、按供应商/模型统计、定价配置、models.dev 定价同步）
- 连通性检查（`stream_check` —— 设置页 advanced 中的 connectivityCheck 与供应商测试按钮）
- 内置余额/额度查询与额度页脚
- 模型列表拉取（`model_fetch`，填模型名时的下拉）
- Codex OAuth / xAI OAuth / Copilot 认证中心
- 本地导入导出、备份、日志配置、目录设置、主题、语言、窗口设置、轻量模式、自动启动、更新检查
- 供应商类 deeplink

---

## 6. 每批必跑的验证

```bash
pnpm typecheck
pnpm test:unit
pnpm format:check
cd src-tauri && cargo clippy --all-targets -- -D warnings
cd src-tauri && cargo test
```

路由回归重点（这些测试**一个都不能删、一个都不能改断言**）：
- `src-tauri/tests/proxy_model_fallback.rs`
- `src-tauri/tests/proxy_commands.rs`
- `src-tauri/tests/provider_service.rs`
- `src-tauri/src/proxy/**` 内的 `#[cfg(test)]` 模块（circuit_breaker、model_fallback、forwarder）
- `src-tauri/src/database/tests.rs` 中迁移相关用例（验证老库能升级）
- 前端：`ModelFallbackHealth`、`ModelFallbackLadderEditor`、`ModelFallbackOptIn`、`modelFallbackHelpers`、`GlobalProxySettings`、`ProviderList`、`ProviderCard*`、`AddProviderDialog`、`EditProviderDialog`、`DeepLinkImportDialog`（provider 用例）

被砍功能自己的测试随功能一起删；`tests/integration/App.test.tsx`、`tests/msw/handlers.ts` 里对应的 mock 和断言同步清理。

**手工冒烟（每批合并前，`pnpm dev`）**：
1. 用一份**上游 cc-switch 旧版本的数据目录**（含 skills/mcp/prompts/profiles，以及 opencode/openclaw/hermes/pi 供应商、universal 供应商、WebDAV/S3 同步配置、会话日志导入的历史用量）启动，不崩溃、无报错弹窗、供应商列表正常；**启动后 `~/.config/opencode`、`~/.openclaw` 等退役应用的配置文件修改时间不变**（证明没被读写）
2. 添加 2 个 Claude 供应商 → 开代理 → 故障转移队列生效 → 手动让一家失败，观察切到另一家
3. 配置全局降级阶梯，健康度面板有数据
4. Codex 官方订阅登录 → 切第三方 → 切回官方，订阅仍可用（`~/.codex/auth.json` 未被污染）
5. 通过 `ccswitch://` 链接导入一个供应商
6. 用量面板有请求记录；旧数据目录里会话日志导入的历史用量仍能显示
7. （第三批后）从 universal 同步出来的 `universal-claude-*` 供应商仍在列表中，可切换、可进故障转移队列

## 7. 每批的清理清单

- `src/i18n/locales/{en,zh,zh-TW,ja}.json`：删掉被砍功能的 key（四个文件保持 key 集合一致）
- `src/lib/api/*.ts`、`src/lib/query/*.ts`、`src/types.ts`：删对应 API 封装和类型
- `lib.rs` 的 `generate_handler!` 列表：删对应命令（当前 312 处 `commands::`）
- `Cargo.toml` / `package.json`：删只被砍功能使用的依赖（如 S3/WebDAV 客户端库、JS 沙箱引擎、json_five 若只有 OMO 在用），删前 `grep` 确认无其他引用
- `README*.md`、`docs/`：删被砍功能的说明
- `tauri.conf.json` / capabilities：删只被砍功能需要的权限（如 shell 打开终端）

## 8. 仓库主人已拍板的问题（2026-10-08）

| 问题 | 结论 | 落在 |
|---|---|---|
| OpenCode：整个砍 / 只砍 OMO / 保留？ | **整个砍**（含 OMO） | 第二批，第 3 节 |
| 会话日志用量导入要不要留？ | **砍**；默认用户都开代理，接受 Codex 官方订阅 / Grok 官方 OAuth 用量不再统计 | 第三批，4.8 |
| Universal Provider 要不要留？ | **砍**；已同步出去的子供应商保留为普通供应商 | 第三批，4.5 |
| 云同步要不要留？ | **砍**；换机器靠本地导出 / 导入 | 第三批，4.2 |

仍待执行者核实后再定的只剩 4.1（`env_manager` 冲突变量是否关乎代理生效）和 4.6（`claude_plugin.rs` 的作用），按各节写的判断标准处理即可，无需再问仓库主人；判断不了再问。
