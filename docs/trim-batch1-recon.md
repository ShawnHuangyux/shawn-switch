# Batch-1 Sections 2.2–2.7 删除影响面 Recon

项目根: `cc-switch-project/cc-switch` 分支 `trim/batch-1-management-screens`
**注意**: skills (2.1) 删除 in-flight，`src/App.tsx` 仍有 92 行 skill 引用、`useSkills.ts` 已删但 `useScanUnmanagedSkills` 仍被引用（另一 worker 收尾）。本报告不再覆盖 skills。

---

## 2.2 MCP 管理

### Rust 端 (src-tauri)
| 路径 | LOC | 备注 |
|---|---|---|
| `src-tauri/src/mcp/mod.rs` | 40 | 仅 re-export |
| `src-tauri/src/mcp/claude.rs` | 149 | |
| `src-tauri/src/mcp/codex.rs` | 847 | |
| `src-tauri/src/mcp/gemini.rs` | 144 | |
| `src-tauri/src/mcp/grokbuild.rs` | 251 | |
| `src-tauri/src/mcp/hermes.rs` | 575 | |
| `src-tauri/src/mcp/opencode.rs` | 356 | |
| `src-tauri/src/mcp/validation.rs` | 69 | |
| `src-tauri/src/services/mcp.rs` | 549 | McpService |
| `src-tauri/src/commands/mcp.rs` | 201 | 14 个 tauri commands |
| `src-tauri/src/claude_mcp.rs` | 601 | live 配置 sync |
| `src-tauri/src/gemini_mcp.rs` | 167 | |
| `src-tauri/src/deeplink/mcp.rs` | 228 | 2.7 联动删 |
| `src-tauri/src/database/dao/mcp.rs` | 268 | |
| **小计** | **4249** | |

### 前端 (src/)
| 路径 | LOC |
|---|---|
| `src/components/mcp/UnifiedMcpPanel.tsx` | 477 |
| `src/components/mcp/McpFormModal.tsx` | 757 |
| `src/components/mcp/McpWizardModal.tsx` | 432 |
| `src/components/mcp/useMcpValidation.ts` | 97 |
| `src/components/deeplink/McpConfirmation.tsx` | 182 |
| `src/lib/api/mcp.ts` | 129 |
| `src/hooks/useMcp.ts` | 100 |
| **小计** | **2174** |

### lib.rs 注册点 (须清)
- L5 `mod claude_mcp;` L16 `mod gemini_mcp;` L23 `mod mcp;`
- L42 `pub use ... McpApps, McpServer, ...`（保留 struct 但删除 re-export 即可）
- L48 `pub use config::get_claude_mcp_path`
- L53-58 `pub use mcp::{...}` 整个 `pub use mcp::{import_from_claude, import_from_codex, import_from_gemini, import_from_grokbuild, ...}` 列表
- L67 `McpService` ← services/mod.rs 同时导出
- L891–940 6 个 `McpService::import_from_*` 首启迁移块（一并删，保留 db.is_mcp_table_empty 调用本身可去）
- L1383–1410 14 个 mcp command 注册（`get_claude_mcp_status`, `read_claude_mcp_config`, `upsert_claude_mcp_server`, `delete_claude_mcp_server`, `validate_mcp_command`, `get_mcp_config`, `upsert_mcp_server_in_config`, `delete_mcp_server_in_config`, `set_mcp_enabled`, `get_mcp_servers`, `upsert_mcp_server`, `delete_mcp_server`, `toggle_mcp_app`, `import_mcp_from_apps`）

### App.tsx 触点
- L80 `import UnifiedMcpPanel` / L97 `import { McpIcon }`（McpIcon 在 BrandIcons）
- L124 View enum `"mcp"` / L159 VALID_VIEWS
- L191 `mcpManagementBusy` state
- L245 hiddenModuleViews `mcp: !visibleModules.mcp`
- L257 pi-shared-feature fallback
- L293 `mcpPanelRef`
- L350 `hasMcpSupport`
- L490 invalidate `["mcp","all"]` queryKey
- L694 combined-busy
- L1101–1106 case "mcp" 渲染
- L1353/L1478/L1481/L1490/L1493/L1498/L1659/L1766 mcp 工具栏 + 侧边栏入口

### i18n
- 顶层 `mcp` 命名空间，128 个叶子 key（zh/en/ja/zh-TW 各一份）
- `settings.moduleVisibility.mcp{,Description}`
- pi.prompts 命名空间与 mcp 无关（属于 prompts）

---

## 2.3 Prompts 管理

### Rust
| 路径 | LOC | 备注 |
|---|---|---|
| `src-tauri/src/services/prompt.rs` | 720 | PromptService |
| `src-tauri/src/commands/prompt.rs` | 115 | 12 commands |
| `src-tauri/src/prompt.rs` | 16 | struct Prompt |
| `src-tauri/src/prompt_files.rs` | 86 | |
| `src-tauri/src/deeplink/prompt.rs` | 86 | 2.7 联动删 |
| `src-tauri/src/database/dao/prompts.rs` | 88 | |
| `src-tauri/src/services/pi_prompt_files.rs` | ? | **跨切：PiPromptPanel 用，见 cross-cutting** |
| **小计（含 pi_prompt_files ~120）** | **~1231** | |

Pi Prompt 部分（保留 pi 但去掉 prompts，需拆）:
- `src/components/prompts/PiPromptPanel.tsx` (242) / `PiNativePromptResources.tsx` (801) — pi 面板内嵌 prompts 入口

### 前端
| 路径 | LOC |
|---|---|
| `src/components/prompts/PromptPanel.tsx` | 332 |
| `src/components/prompts/PromptLibrary.tsx` | 115 |
| `src/components/prompts/PromptFormPanel.tsx` | 157 |
| `src/components/prompts/PromptListItem.tsx` | 83 |
| `src/components/prompts/PromptToggle.tsx` | 41 |
| `src/components/prompts/PiPromptPanel.tsx` | 242 |
| `src/components/prompts/PiNativePromptResources.tsx` | 801 |
| `src/components/deeplink/PromptConfirmation.tsx` | 63 |
| `src/lib/api/prompts.ts` | 103 |
| `src/hooks/usePromptActions.ts` | 281 |
| **小计** | **2218** |

### lib.rs 注册点
- L29-30 `mod prompt; mod prompt_files;`
- L60 `pub use prompt::Prompt;`
- L67 `PromptService` 从 services/mod.rs
- L945–966 首启 `PromptService::import_from_file_on_first_launch` 块
- L1411–1423 12 个 prompt command（`get_prompts`, `upsert_prompt`, `delete_prompt`, `enable_prompt`, `import_prompt_from_file`, `get_current_prompt_file_content`, `get_pi_prompt_file`, `replace_pi_prompt_file`, `delete_pi_prompt_file`, `list_pi_prompt_templates`, `upsert_pi_prompt_template`, `delete_pi_prompt_template`）

### App.tsx 触点
- L81–84 `PromptPanel` 等 import
- L121 `"prompts"` view / L156 VALID_VIEWS
- L194–195 busy state
- L246 hiddenModuleViews `prompts:`
- L290-292 promptPanelRef / promptPrimaryAction
- L694 busy 合成
- L1064–1073 case "prompts"
- L1347/L1462/L1740 工具栏入口

### i18n
- 顶层 `prompts` 命名空间 40 叶子
- `pi.prompts` 67 叶子（pi 命名空间子树）
- `settings.moduleVisibility.prompts{,Description}`
- 无顶层 `prompt` 命名空间（注意）

---

## 2.4 Sessions

### Rust
| 路径 | LOC | 备注 |
|---|---|---|
| `src-tauri/src/session_manager/mod.rs` | 365 | |
| `src-tauri/src/session_manager/terminal/mod.rs` | 440 | |
| `src-tauri/src/session_manager/providers/mod.rs` | 9 | |
| `src-tauri/src/session_manager/providers/claude.rs` | 500 | |
| `src-tauri/src/session_manager/providers/codex.rs` | 997 | |
| `src-tauri/src/session_manager/providers/gemini.rs` | 258 | |
| `src-tauri/src/session_manager/providers/hermes.rs` | 603 | |
| `src-tauri/src/session_manager/providers/opencode.rs` | 1001 | |
| `src-tauri/src/session_manager/providers/openclaw.rs` | 473 | |
| `src-tauri/src/session_manager/providers/pi.rs` | 1106 | |
| `src-tauri/src/session_manager/providers/grokbuild.rs` | 296 | |
| `src-tauri/src/session_manager/providers/utils.rs` | 185 | |
| `src-tauri/src/commands/session_manager.rs` | 119 | |
| `src-tauri/src/codex_state_db.rs` | 100 | cross-cut by history_migration |
| **小计** | **6452** | |
| *`src-tauri/src/services/session_usage*.rs`* | *7832* | **不删；属于用量统计**（但 `session_usage_pi.rs` 依赖 `session_manager::providers::pi`，须处理） |

### 前端
| 路径 | LOC |
|---|---|
| `src/components/sessions/SessionManagerPage.tsx` | 1803 |
| `src/components/sessions/SessionMessageItem.tsx` | 123 |
| `src/components/sessions/SessionToc.tsx` | 137 |
| `src/components/sessions/SessionItem.tsx` | 110 |
| `src/components/sessions/utils.ts` | 251 |
| `src/components/settings/TerminalSettings.tsx` | 114 |
| `src/lib/api/sessions.ts` | 54 |
| `src/hooks/useSessionSearch.ts` | 72 |
| `session-manager.md` (root doc) | 268 |
| **小计** | **2932** |

### lib.rs 注册点
- L34 `mod session_manager;`
- L1424–1426 Pi session discovery command `commands::get_pi_session_discovery`（**注意：在 pi.rs 中定义但调用了 `session_manager::providers::pi::session_discovery`，须拆**）
- L1545–1550 5 个 session_manager commands: `list_sessions`, `get_session_messages`, `delete_session`, `delete_sessions`, `launch_session_terminal`
- L962 `handleOpenTerminal` 调 `providersApi.openTerminal` → 后端 L1555 `commands::open_provider_terminal`（在 `commands/misc.rs` L3684，使用 `session_manager::terminal`，删除时把 open_provider_terminal 一起删）
- codex_state_db 在 L? 由 lib.rs `mod codex_state_db;`

### codex_state_db.rs 跨界
- 100 行小工具，被 `src-tauri/src/codex_history_migration.rs` 大量使用（不删除 history_migration；只去掉 state_db 模块即可，history_migration 需删除其 codex_state_db 相关迁移函数）

### App.tsx 触点
- L99 `SessionManagerPage` import
- L127/L162 view 列表
- L247 hiddenModuleViews `sessions:`
- L255/L262/L332 session view 兼容性
- L340 `hasSessionSupport`
- L599/L676/L1285 `sessionStorage`（**注意这是浏览器 API，不要误删**）
- L962–985 handleOpenTerminal
- L1120–1122 case "sessions"
- L1189 onOpenTerminal prop
- L1359/L1711/L1754 入口

### i18n
- 顶层 `sessionManager` 命名空间 82 叶子
- `settings.moduleVisibility.sessions{,Description}`
- 注意 `pi.prompts` 命名空间是 prompts 的，与 sessions 无关

### lib query
- `src/lib/query/queries.ts` L11, L309, L320
- `src/lib/query/mutations.ts` L5, L393–422

---

## 2.5 Profiles

### Rust
| 路径 | LOC | 备注 |
|---|---|---|
| `src-tauri/src/services/profile.rs` | 656 | **跨界：McpService/PromptService/SkillService，见 cross-cutting** |
| `src-tauri/src/commands/profile.rs` | 195 | 6 commands |
| `src-tauri/src/database/dao/profiles.rs` | ~150（估算）| |
| `src-tauri/src/tray.rs` (profile 相关段) | ~150 LOC | L397–478 + L813–893 + L1042 |
| **小计** | **~1150** | |

### 前端
| 路径 | LOC |
|---|---|
| `src/components/profiles/ProfileSwitcher.tsx` | 253 |
| `src/components/profiles/ProfileManageDialog.tsx` | 195 |
| `src/components/profiles/scope.ts` | 36 |
| `src/lib/api/profiles.ts` | 109 |
| `src/lib/query/profiles.ts` | 153 |
| **小计** | **746** |

### lib.rs 注册点
- L49 `pub use database::{Database, Profile}` 中 Profile
- L65 `profile::{ProfilePayload, ProfileScope, ProfileService}` 从 services
- L1428–1434 6 个 command: `list_profiles`, `create_profile`, `update_profile`, `delete_profile`, `clear_current_profile`, `apply_profile`
- L1555 之后 misc 内 `open_provider_terminal` 不动 profile

### tray.rs 触点 (line ranges from grep)
- L397–478 `handle_profile_tray_event`
- L813–893 构建 profiles 子菜单
- L1042 dispatch 钩子

### App.tsx 触点
- L67 `ProfileSwitcher` import
- L488–491 useTauriEvent "profile-applied"
- L1437–1442 渲染 switcher（受 `settingsData?.showProfileSwitcher` 控制）

### settings.rs
- L429 `show_profile_switcher: bool` 字段 + L566 default fn + L589 default 值
- Frontend `AppVisibilitySettings.tsx` L93–96 showProfileSwitcher 控件（**该控件随 profiles 一起删，AppVisibilitySettings.tsx 仅移除这一段**）

### i18n
- 顶层 `profiles` 命名空间 29 叶子（switcherTooltip, none, searchPlaceholder, empty, createFromCurrent, ...）
- `settings.appVisibility.showProfileSwitcher{,Description}`
- 注意：`openclaw.tools.profile*` / `omo.editProfile` 等 **不相关的** profile 字符串，不要删

### lib query
- `src/lib/query/profiles.ts`（整文件）
- `src/lib/api/index.ts` 内的 re-export

---

## 2.6 ModuleVisibility

**注意**: 任务描述提到 `ModuleVisibilitySettings.tsx` 已被 "main trim" 删除，但实际**仍存在**（96 LOC，未 commit、未 staged 删除）。该任务可能错记。需要随批次删。

### 涉及文件
| 路径 | LOC | 操作 |
|---|---|---|
| `src/components/settings/ModuleVisibilitySettings.tsx` | 96 | 删文件 + 在 `SettingsPage.tsx` L41, L265 移除 |
| `src/types.ts` L317–324 `VisibleModules` interface + L429 `visibleModules?` 字段 | ~10 | 简化或删除；VisibleApps 保留 |
| `src/config/appConfig.tsx` L43 (`ModuleId`)、L44–50 (`MODULE_IDS`)、L58–65 (`DEFAULT_VISIBLE_MODULES`) | ~25 | 全删 |
| `src-tauri/src/settings.rs` L93–120 `VisibleModules` struct + L471 `visible_modules: Option<...>` 字段 + L598 default None | ~20 | 删 |
| `src/App.tsx` L114 (`DEFAULT_VISIBLE_MODULES`)、L211–225 (`visibleModules` memo)、L237–253 (`hiddenModuleViews`)、`visibleModules.skills|mcp|prompts|sessions` 各判断 | ~30 | 删 |
| `src/components/settings/AppVisibilitySettings.tsx` | 137 | 保留 (showProfileSwitcher 段单独删) |

### i18n
- `settings.moduleVisibility` 整个 dict (12 叶子) → 删
- `settings.appVisibility.showProfileSwitcher{,Description}` → 随 2.5 删

### `visibleModules.workspace` 注意
若 workspace view 仍需保留开关，则 ModuleVisibility 框架可能不能完全删（决策点：要么连 workspace 一起 hardcode visible，要么保留 settings.visibleModules 仅含 workspace）。

---

## 2.7 Deeplink 瘦身

### 现状
| 路径 | LOC | 处置 |
|---|---|---|
| `src-tauri/src/deeplink/mod.rs` | 138 | **瘦身**：去掉 `mod mcp/prompt/skill` + re-export，去掉 DeepLinkImportRequest 内 prompt/mcp/skill 专用字段（content/description/apps/repo/directory/branch）|
| `src-tauri/src/deeplink/parser.rs` | 374 | **瘦身**：删 `parse_prompt_deeplink`/`parse_mcp_deeplink`/`parse_skill_deeplink` 及 match 分支；保 `parse_provider_deeplink` |
| `src-tauri/src/deeplink/mcp.rs` | 228 | 删（属 2.2）|
| `src-tauri/src/deeplink/prompt.rs` | 86 | 删（属 2.3）|
| `src-tauri/src/deeplink/skill.rs` | — | 已删（2.1）|
| `src-tauri/src/deeplink/provider.rs` | 1187 | **保留** |
| `src-tauri/src/deeplink/utils.rs` | 99 | **保留**（若 mcp/prompt 共用则需挑） |
| `src-tauri/src/deeplink/tests.rs` | 995 | 大幅削减：删 prompt/mcp/skill 用例 (L883, L913, L937 等) |

### `commands/deeplink.rs` 触点
- L1–4 import：去 `import_mcp_from_deeplink` / `import_prompt_from_deeplink` / `import_skill_from_deeplink`
- L42+ `import_from_deeplink_unified` match 分支：删 `"prompt"`, `"mcp"`, `"skill"` 三分支，仅保留 `"provider"`
- 注意 dangling: 当前 build 已经因 skill.rs 删除而 broken（L3 还引用 `import_skill_from_deeplink`）— in-flight 由另一 worker 修。

### lib.rs 注册点
- L50, L261, L1472–1475（`parse_deeplink`, `merge_deeplink_config`, `import_from_deeplink`, `import_from_deeplink_unified`）— command 本身保留
- L1772 deeplink url 接收处理

### 前端
| 路径 | 处置 |
|---|---|
| `src/components/DeepLinkImportDialog.tsx` | 瘦身：删 Prompt/Mcp/Skill 分支渲染 (L303, L306, L309) + 删相关 toast (L126–183) + import |
| `src/components/deeplink/PromptConfirmation.tsx` | 删（2.3）|
| `src/components/deeplink/McpConfirmation.tsx` | 删（2.2）|
| `src/components/deeplink/SkillConfirmation.tsx` | 已删（2.1）|
| `src/utils/deeplinkRisk.ts` | 可能含 mcp/prompt/skill 风险字段——逐项检查保留 provider 相关 |
| `src/utils/deepLinkConfigPreview.ts` | 同上 |
| `src/lib/api/deeplink.ts` | 瘦身：去 mcp/prompt 类型 |

### i18n
- 顶层 `deeplink` 命名空间 77 叶子：删 `deeplink.importPrompt` / `importMcp` / `*mcpPartialSuccess*` / `*mcpImportSuccess*` / `*promptImportSuccess*` / `*skillImportSuccess*` 等 mcp/prompt/skill 专属键，保留 provider 路径

---

## Cross-module cascade 警告

| 文件 | 问题 |
|---|---|
| `src-tauri/src/services/profile.rs` | **大依赖**: 使用 `McpService` (L23, toggle_app) + `PromptService` (L23, enable_prompt) + `SkillService` (已被 2.1 删)。删除 2.2/2.3 必须先删 profile.rs (2.5) 或先把 profile.rs 中 mcp/prompt 字段一并删。`ProfilePayload.mcp` / `ProfilePayload.prompts` 字段必须随 2.5 删。 |
| `src-tauri/src/services/sync_protocol.rs` | L70–73 + L500–504 列举 `"mcp_servers"`, `"prompts"`, `"profiles"` 表名作为 auto-sync 触发器。表保留也无害（只是永不触发）。**可保留** 但建议同步清理。 |
| `src-tauri/src/services/provider/live.rs` + `mod.rs` | 调用 `McpService::sync_enabled_for_app` / `sync_all_enabled` (L1468/L1548, L111)。**强依赖** —— 删除 2.2 时这些行必须移除。`strip_*_mcp_servers_from_settings` 函数引用也可一并清。 |
| `src-tauri/src/services/proxy.rs` | L739, L778, L2862, L2921, L3219+ `preserve_toml_mcp_servers_from_existing_config`。**强依赖**；删除时这些 preserve 调用应一并去掉（保留函数体也行，删调用即可）。 |
| `src-tauri/src/database/backup.rs` | L683 备份 mcp_servers 表 + L1329 import 测试。删表或保留备份兼容旧存档 —— 决策点。 |
| `src-tauri/src/database/schema.rs` | L64, L77, L345 建 mcp_servers/prompts/profiles 表 + L617+ add_column_if_missing。建议保留 schema（已存在用户库；删 CREATE 也无碍新装但旧库要 DROP/IGNORE）。**保守做法**：保留 CREATE TABLE，不删 schema。 |
| `src-tauri/src/database/migration.rs` | L53, L56, L121 `migrate_mcp_servers`, L152 `migrate_prompts` 从 JSON 配置迁库。删除 2.2/2.3 时这些迁移可一并删（v3.2 后已不需要）。 |
| `src-tauri/src/app_config.rs` | 持有 `McpApps`/`McpServer`/`McpConfig`/`McpRoot`/`PromptConfig`/`PromptRoot`/`MultiAppConfig.prompts` 等 struct。这些 struct 被旧 v1 配置解析引用，**建议保留** 用于向后兼容（解析后不落地即可）。L42 lib.rs re-export 需删。 |
| `src-tauri/src/codex_history_migration.rs` | 大量使用 `codex_state_db::{codex_state_db_paths, migrate_codex_state_db_provider_bucket, backup_codex_state_db, ...}`。**不要把 codex_state_db.rs 一并删**——或同时删除 history_migration 中的相关函数（影响范围大） |
| `src-tauri/src/services/session_usage_pi.rs` | L136, L179, L182, L262, L264 调用 `crate::session_manager::providers::pi::{session_files, MAX_SESSION_BYTES, MAX_TREE_ENTRIES}`。删除 2.4 时**必须把 session_usage_pi 一起改造或删除**——这是把 Pi 直接 session 用量导入到统计的地方。**保守做法**：保留 session_manager/providers/pi.rs 中常量+session_files()，删除其他。 |
| `src-tauri/src/commands/pi.rs` | L4 `use crate::session_manager::providers::pi::PiSessionDiscovery;` L25 `session_discovery()`。**必须删/拆**。lib.rs L1424 `get_pi_session_discovery` 也删。 |
| `src-tauri/src/commands/misc.rs` | L3684 `open_provider_terminal` 调 `session_manager::terminal`。删 2.4 时把该 command 一并删 + lib.rs L46 `pub use commands::open_provider_terminal` + L1555 注册。 |
| `src/components/prompts/PiPromptPanel.tsx` + `PiNativePromptResources.tsx` | 被 pi 详情页嵌入？ grep 显示仅被自身/`App.tsx` 引用 → 整组删除即可。 |
| `src/components/DeepLinkImportDialog.tsx` | 引用 SkillConfirmation（已删）→ build 已 broken，本批一并清理。 |
| `src/hooks/useSkills.helpers.ts` / `useSkills.ts` | 已删但 `App.tsx`/`SettingsPage.tsx` 仍 import → in-flight 由 skills worker。报告不覆盖。 |
| `src/components/settings/AppVisibilitySettings.tsx` | L93–96 showProfileSwitcher 段需移除（profiles 删除时）；**整文件不删**，其余 app 开关保留。 |
| `src/App.tsx` sessionStorage 用法 (L599/L676/L1285) | **浏览器 API，与 sessions 模块无关 —— 不要误删**。 |

---

## LOC 估算汇总

### Rust (src-tauri)
| 模块 | LOC |
|---|---|
| 2.2 MCP | 4249 |
| 2.3 Prompts (incl pi_prompt_files est 120) | ~1231 |
| 2.4 Sessions (session_manager + cmd + codex_state_db) | 6452 |
| 2.4 Sessions - codex_state_db (因 cross-cut 不可删) | -100 |
| 2.4 Sessions 净 | ~6352 |
| 2.5 Profiles | ~1150 |
| 2.6 ModuleVisibility (rust 部分) | ~20 |
| 2.7 Deeplink 瘦身 (减少量) | ~1500 |
| **Rust 净删除估算** | **~14500** |

### TypeScript/TSX (src/)
| 模块 | LOC |
|---|---|
| 2.2 MCP | 2174 |
| 2.3 Prompts | 2218 |
| 2.4 Sessions | 2932 |
| 2.5 Profiles | 746 |
| 2.6 ModuleVisibility | ~150 |
| 2.7 Deeplink 瘦身 (DeepLinkImportDialog + utils 减量，不删整文件) | ~400 |
| **TS/TSX 净删除估算** | **~8600** |

### 文档 + i18n 附加
- `session-manager.md` 268 LOC
- i18n 删 key: mcp 128 + prompts 40 + pi.prompts 67 + sessionManager 82 + profiles 29 + settings.moduleVisibility 12 + settings.appVisibility.showProfileSwitcher 2 + deeplink 子集 ≈ ~360 叶子 × 4 语言 = **~1440 行 JSON**

---

## 删除顺序建议

1. **2.5 Profiles**（最先） — 因为 profile.rs 依赖 McpService/PromptService。先删 profile，相当于把 mcp/prompt 的调用方先消除。
2. **2.6 ModuleVisibility** — 删完后 App.tsx hiddenModuleViews 不复存在，2.2/2.3/2.4 的 view fallback 自然消失。
3. **2.4 Sessions** — 解除 session_usage_pi / commands/pi / misc.open_provider_terminal 三处耦合。
4. **2.2 MCP** — 清理 services/provider/live+mod、services/proxy、deeplink/mcp 调用点。
5. **2.3 Prompts** — 清理 pi_prompt_files、deeplink/prompt。
6. **2.7 Deeplink 瘦身** — 最后做，因为依赖 mcp/prompt/skill 分支已全部不存在。
7. i18n 清理统一最后扫一次。
