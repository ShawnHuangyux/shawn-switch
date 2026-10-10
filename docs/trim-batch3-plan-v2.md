# cc-switch 精简 · 第三批剩余工作执行方案（v2）

> 生成：2026-10-10，基于 `trim/batch-3-power-features` @ `46829f38` 的代码逐条核实。
> **本文取代** 上一版交接文档《cc-switch-瘦身剩余执行方案.md》。两者冲突时以本文为准。
> 背景与总原则仍以仓库里的 `docs/trim-plan.md` 为准（产品定位、红线、第 5 节"明确保留"）；本文只管剩余工作怎么做。

---

## 0. 先读：相对上一版交接文档的修正

上一版对进度的描述和大部分锚点是对的，检查也确实全绿（我独立复跑过）。但以下几处照做会出问题，**以本文为准**：

| # | 上一版写法 | 实际情况 | 本文处理 |
|---|---|---|---|
| 1 | §4.3 删 `UsageScript` 结构体、`has_usage_script_enabled`、整个 `UsageScriptModal.tsx` | `UsageScript` 是**全部内置额度查询**（balance / token_plan / official_subscription / github_copilot、火山 AK/SK、智谱团队版 ID、自动查询间隔）的配置载体；`UsageScriptModal` 是这 7 种模板**唯一**的配置入口 | 结构体和配置界面保留，只删 JS 执行能力（§4.3） |
| 2 | §4.3 删 `schema.rs:1213` 的 usage_script backfill | 那是 `copilot → github_copilot` 模板改名迁移，服务的是保留的 Copilot 额度查询；且 `schema.rs` 是红线 | **不动** |
| 3 | §4.3 只是"删脚本" | NewAPI 中转站余额模板本身就是 JS 脚本；`balance.rs` 只覆盖 DeepSeek/StepFun/SiliconFlow/OpenRouter/Novita | 把 NewAPI 改写成 Rust 原生查询（§4.3，见第 8 节决策 1） |
| 4 | §4.2 删 `commands/sync_support.rs`、`services/sync_protocol.rs` 整个文件 | 本地导入/导出（`import_export.rs`）依赖其中的 `run_post_import_sync` 等函数和 `sync_mutex` | `sync_support.rs` 保留，`sync_mutex` 迁走后再删 `sync_protocol.rs`（§4.2） |
| 5 | §4.8 删整个 `session_usage_codex.rs` | `schema.rs:1590` 的 v15→v16 迁移直接调用其中的 `reset_codex_usage_on_conn`，删了编译不过 | 该文件保留为"仅供迁移"的瘦身版，`schema.rs` 一行不改（§4.8） |
| 6 | §4.8 未提及 | 用量面板 `UsageDashboard.tsx`（红线）里有"重建 Codex 用量"按钮，调 `rebuild_codex_usage`；§4.8 后它只会删历史、不会重导 | 新增受控例外，删掉这个维护项（§4.8） |
| 7 | §4.4 "纯删 2 文件，用来热身" | 它同时是"候选端点管理"（预设里 191 处 `endpointCandidates` + 4 个自定义端点命令），测速命令写在红线文件 `commands/provider.rs` 里 | **暂缓**，等仓库主人确认（§4.4） |
| 8 | 基线 `ee0bd743` | trim 分支是从 main `455e3c57` 切出的；main 那个提交本身改了 `codex_config.rs`/`services/proxy.rs`，用 `ee0bd743` 做红线 diff 会误报 | 一律用 **`main`（455e3c57）** 作基线 |
| 9 | §7 悬空 invoke 扫描脚本 | sed 后残留 `"`，所有命令都被报为悬空；且漏掉 `invoke<T>(...)` 写法 | 用本文第 3 节的修正版 |
| 10 | §4.5 "commands/provider.rs ~881 起整段删" | 881 是 `update_endpoint_last_used`，894 是 `update_providers_sort_order`（核心排序） | Universal 段从 **903** 行开始（§4.5） |
| 11 | §4.1 已完成 | 计划 4.1 要求：若环境变量冲突检测关乎代理生效，**保留只读检测横幅**。被删的检测器扫的正是 `ANTHROPIC*`/`OPENAI*`/`GEMINI*`，文案"可能会覆盖您的配置"——属于应保留的情况，但被整体删除且未记录判断 | 补一个小提交恢复只读检测（§4.1-fix） |

---

## 1. 现状与开工准备

| 项 | 值 |
|---|---|
| 仓库 | `/Users/huangshawn/Downloads/代码/cc-switch-project/cc-switch` |
| 分支 | `trim/batch-3-power-features`（继续在此分支，每节一个提交，不 rebase） |
| HEAD | `46829f38`（§4.1） |
| 基线 | **`main` = `455e3c57`**（不是 `ee0bd743`） |
| 已完成 | batch-1（管理台）、batch-2（退役 4 个非代理应用）、batch-3 §4.1（CLI 工具安装器） |
| 当前门禁（实测） | typecheck 0 错误；vitest 98 文件 / 643 用例；format 通过；clippy 通过；cargo test lib 2287 passed + 11 个集成套件全绿 |

**开工第一步**：本文件 `docs/trim-batch3-plan-v2.md` 是新加的未跟踪文件，会让 `git status` 不干净。先单独提交它：

```bash
git add docs/trim-batch3-plan-v2.md
git commit -m "docs(trim): batch-3 remaining plan v2"
```

然后复跑一次第 3 节的全部门禁，把数字记为你自己的基线。

**已决、不要重做**：4.6 Claude 插件配置保留；4.7 Codex 历史会话归桶迁移本批不砍；OpenCode Zen/Go **供应商预设**保留；`types/usage.ts`、`UsageDashboard.tsx` 里 `opencode`/`pi` 历史用量标签保留；`universal_providers` / `session_log_sync` / `session_usage_dedup` 表保留。

---

## 2. 红线与受控例外

### 2.1 红线（逻辑不许改）

同 `docs/trim-plan.md` 第 1 节：`proxy/**`、`services/proxy.rs`、`services/provider/**`、`commands/{proxy,failover,provider,global_proxy}.rs`、`database/schema.rs`、`migration.rs`、`dao/proxy.rs`、`codex_config.rs`、`commands/auth.rs`、`model_capabilities.rs`、前端 `components/proxy/**`、`components/usage/**` 及路由相关组件、供应商 deeplink、`AppType` 9 个变体及退役应用结构体字段。

**`schema.rs` / `migration.rs` 本批零改动**（包括注释）。

### 2.2 受控例外（完整清单，只允许这些）

每一处都要在 PR 描述里逐条列出：文件、行号、删了/改了什么。**不得**顺带改任何路由逻辑。若红线文件出现本表以外的编译错误 → **停下问人**。

| 红线文件 | 允许的改动 | 节 | 来源 |
|---|---|---|---|
| `lib.rs` 947–954 | 删 WebDAV/S3 自动同步 worker 启动 | 4.2 | 原计划 |
| `database/mod.rs` 83–94 及 119、196 行调用 | 删整个 `register_db_change_hook`（函数体只剩两个同步回调，删完是空钩子，连注册一起删） | 4.2 | 原计划（扩大到整个钩子） |
| `services/provider/mod.rs` 5678–5812 | 删 Universal 方法块（到文件末尾） | 4.5 | 原计划 |
| `commands/provider.rs` 903–985 | 删 Universal 命令段（**不得触及 892–901 `update_providers_sort_order`**） | 4.5 | 原计划 |
| `lib.rs` 1085–1127 | 会话同步循环替换为一次性 `backfill_missing_usage_costs`（1128 行的 `});` 是外层启动任务的结尾，保留） | 4.8 | 原计划 |
| `components/usage/UsageDashboard.tsx` | 只删"重建 Codex 用量"维护项（见 §4.8） | 4.8 | **新增** |
| `services/provider/usage.rs`、`services/provider/mod.rs` 5204–5239 | 删 JS 脚本执行路径（见 §4.3） | 4.3 | **新增** |
| `commands/provider.rs` `query_provider_usage_inner` 及 `testUsageScript` | 加 NewAPI 原生分支、脚本兜底改为"已移除"结果、删 `testUsageScript` | 4.3 | **新增** |
| （仅当 4.4 被确认砍）`commands/provider.rs` 833–892、`services/provider/endpoints.rs`、`services/provider/mod.rs` 中对应包装 | 删测速与自定义端点命令 | 4.4 | 待确认 |

除上表外，批 2 已做过的红线改动（`ensure_app_active` 拦截、退役应用分支删除、`codex_config.rs` 一行注释）已核实合规，不用再动。

---

## 3. 门禁与自检（每节提交前全部实跑）

```bash
cd /Users/huangshawn/Downloads/代码/cc-switch-project/cc-switch
pnpm typecheck
pnpm vitest run
pnpm format:check
cd src-tauri
cargo clippy --all-targets -- -D warnings
cargo test --all-targets      # 可能较久，后台跑
```

**悬空 invoke 扫描（修正版，结果必须为空；`update_tray_menu` 直接注册在 lib.rs，是已知误报）：**

```bash
comm -23 <(grep -rhoE 'invoke(<[^>]*>)?\(\s*"[a-z_0-9]+' src | sed -E 's/.*"//' | sort -u) <(grep -oE 'commands::[a-z_0-9]+' src-tauri/src/lib.rs | sed 's/commands:://' | sort -u)
```

**反向扫描（后端注册了、前端已无人调用的命令）**：每节做完后对比开工前的输出，**本节新增出现的**必须一并删。基线（HEAD `46829f38`）已有 20 个预存项，例如 `is_proxy_running`、`switch_proxy_provider`、`import_from_deeplink`、`open_zip_file_dialog`；它们可能被托盘、测试或旧路径使用，不在本批范围内，别顺手删（`open_zip_file_dialog` 疑似 batch-1 Skills 的遗留，可以单独核实后另提）。

```bash
comm -13 <(grep -rhoE 'invoke(<[^>]*>)?\(\s*"[a-z_0-9]+' src | sed -E 's/.*"//' | sort -u) <(grep -oE 'commands::[a-z_0-9]+' src-tauri/src/lib.rs | sed 's/commands:://' | sort -u)
```

**i18n 四语言 key 集合一致：**

```bash
node -e "const L=['en','zh','zh-TW','ja'];const k=o=>{let r=[];const w=(x,p='')=>{for(const i in x){x[i]&&typeof x[i]==='object'?w(x[i],p+i+'.'):r.push(p+i)}};w(o);return new Set(r)};const S=Object.fromEntries(L.map(l=>[l,k(require('./src/i18n/locales/'+l+'.json'))]));let ok=true;for(const a of L)for(const b of L)if(a<b){const d=[...S[a]].filter(x=>!S[b].has(x)).length+[...S[b]].filter(x=>!S[a].has(x)).length;if(d){ok=false;console.log(a,b,d)}}console.log(ok?'i18n OK':'i18n MISMATCH')"
```

**红线 diff**（`<起点>` = 本节开工前的 HEAD）：输出只能出现第 2.2 节列出的文件。

```bash
git diff --stat <起点>..HEAD -- src-tauri/src/proxy src-tauri/src/services/proxy.rs src-tauri/src/services/provider src-tauri/src/commands/proxy.rs src-tauri/src/commands/failover.rs src-tauri/src/commands/provider.rs src-tauri/src/commands/global_proxy.rs src-tauri/src/database/schema.rs src-tauri/src/database/migration.rs src-tauri/src/database/dao/proxy.rs src-tauri/src/codex_config.rs src-tauri/src/commands/auth.rs src-tauri/src/model_capabilities.rs src/components/proxy src/components/usage
```

**格式化**：只对改过的 `.rs` 跑 `rustfmt --edition 2021 <file...>`（仓库有预存 rustfmt 漂移，别格式化无关文件）；前端改过的文件 format 报错时跑 `npx prettier --write <file>`。

**提交信息**：`trim(batch-3): 4.x <英文短语>`，ASCII，**正文写清本节的受控例外清单和删掉的测试**（§4.1 的提交没有正文，这次补上）。

**工作方式**：子代理/子进程的自报不算证据，所有门禁由你独立复跑；若用子代理必须串行（上轮踩过 API 限流）；某节删除后大面积炸测试 → `git restore .` 回滚，改更细颗粒度重来。

---

## 4. 执行顺序

```
§4.1-fix → §4.2 → §4.5 → §4.8 → §4.3 → （§4.4 待确认）
```

- 前四个**不依赖任何待定决策**，可以直接开工。
- §4.3 按第 8 节决策 1 的默认方案（B）写；仓库主人若改选 A/C，按第 8 节的说明调整。
- §4.4 默认**不做**，除非仓库主人确认。

> 下文行号均为 HEAD `46829f38` 实测；前面的节做完后行号会漂移，以 grep 锚点为准。

---

### §4.1-fix 恢复只读的环境变量冲突检测

**为什么**：用户 shell 或系统里残留的 `ANTHROPIC_*` / `OPENAI_*` / `GEMINI_*` / `XAI_API_KEY` 会覆盖 cc-switch 写入的配置，导致切换或代理接管看似成功、实际不生效。这类问题只靠提示就能定位，是计划 4.1 明确要求保留的部分。**只恢复检测和提示，不恢复删除、备份、还原。**

**后端**
- 从 main 恢复 `src-tauri/src/services/env_checker.rs`（`git show main:src-tauri/src/services/env_checker.rs`），原样保留 `check_env_conflicts`、关键字表（claude/codex/gemini/grokbuild）、Windows 注册表与 Unix 进程环境 + shell 配置文件扫描，以及它自带的单测。
- `services/mod.rs` 加回 `pub mod env_checker;`。
- 新建 `commands/env.rs`，**只有** `check_env_conflicts(app: String)` 一个命令；`commands/mod.rs` 和 `lib.rs` 注册它。
- `Cargo.toml`：在 `[target.'cfg(target_os = "windows")'.dependencies]` 加回 `winreg = "0.52"`（§4.1 删它是因为只有 env 模块用，这里恢复同一个用途）。
- 对退役应用 `check_env_conflicts` 返回空列表即可（关键字表本来就没有它们）。

**前端**
- 恢复 `src/types/env.ts`（只要 `EnvConflict`）。
- 恢复 `src/lib/api/env.ts` 的 `checkEnvConflicts` 和 `checkAllEnvConflicts`（应用列表固定为 `["claude","codex","gemini","grokbuild"]`），**不要** `deleteEnvVars` / `restoreEnvBackup`。
- 恢复 `src/components/env/EnvWarningBanner.tsx` 的只读版：标题 + 数量 + 展开详情（变量名 / 值 / 来源）+ 关闭按钮；**去掉**全选、勾选、删除、确认框、备份提示。加一行说明："请手动从上述位置删除这些变量，然后重启终端或应用。"
- `App.tsx`：恢复启动时检测 + 切换应用时检测 + `sessionStorage` 记住已关闭（参考 `git show 46829f38 -- src/App.tsx` 里被删的那两段 `useEffect` 和横幅挂载，去掉 `onDeleted`）。
- i18n：恢复 `env.warning.*`、`env.actions.expand/collapse`、`env.field.*`、`env.source.*`，新增一个手动处理说明 key；四语言同步。

**验证**：门禁全绿；本机 `export ANTHROPIC_BASE_URL=http://x` 后从该终端 `pnpm dev`，横幅出现且没有删除按钮。

**提交**：`trim(batch-3): 4.1 restore read-only env conflict banner`

---

### §4.2 云同步（WebDAV + S3）—— 砍

**后端删除**
- 整文件删：`services/webdav.rs`、`services/webdav_sync.rs`、`services/webdav_sync/`（目录，含 `archive.rs`）、`services/webdav_auto_sync.rs`、`services/s3.rs`、`services/s3_sync.rs`、`services/s3_auto_sync.rs`、`commands/webdav_sync.rs`、`commands/s3_sync.rs`。
- `services/sync_protocol.rs`：**先迁出 `sync_mutex()`**（44–47 行，4 行函数）到 `commands/sync_support.rs`，把 `commands/import_export.rs` 第 15 行和第 207 行的 `use crate::services::sync_protocol::sync_mutex` 改为新路径，**然后**再删整个 `sync_protocol.rs`。这把锁仍在串行化"本地导入 / 备份恢复"，不能丢。
- **`commands/sync_support.rs` 保留**：`run_post_import_sync`、`post_sync_warning_from_result`、`success_payload_with_warning`、`attach_warning` 都被本地导入（`import_export.rs:9,63,67,175`）使用。文件名可以不改，减少无关 diff。
- `services/mod.rs` 删 11–13、23、26–28 行的 `pub mod`；`commands/mod.rs` 删 `mod s3_sync;` / `mod webdav_sync;` 及两条 `pub use`（保留 `mod sync_support;`）。
- `lib.rs`：**受控例外** 947–954 删两个 `start_worker`；1269–1278 一带的 `webdav_*` / `s3_*` 命令注册全部删。
- `database/mod.rs`：**受控例外** 删整个 `register_db_change_hook`（83–94）及 119、196 行两处调用。
- `settings.rs`：删 `WebDavSyncStatus`、`WebDavSyncSettings`、`S3SyncSettings` 及其 impl（106–301 行），删 `AppSettings` 的 `webdav_sync` / `s3_sync` / `webdav_backup` 字段（501–509）、默认值（584–586）、normalize 段（669–680）、`get_settings_for_frontend` 里的清密码段（790–796）、`get/set_webdav_sync_settings` 等访问器（1142 起）。
  - 已核实 `AppSettings` 没有 `deny_unknown_fields`，删字段后老 settings.json 里的这些 key 会被忽略，下次保存时自然消失（即"不主动写回"凭据）。
- `commands/settings.rs`：删 17–40 行 webdav/s3 合并逻辑，以及 345–520 行与之对应的测试（属于被砍功能的测试）。
- `Cargo.toml`：删 `zip`（已核实只有 `webdav_sync/archive.rs` 使用；删前再 `rg 'zip::' src-tauri/src` 确认为空）。`hmac`、`sha2`、`reqwest` 保留。

**前端删除**
- `src/components/settings/WebdavSyncSection.tsx` 整个删；`tests/components/WebdavSyncSection.test.tsx` 删。
- `SettingsPage.tsx` 里 advanced 的 `cloudSync` 项；`App.tsx`、`types.ts`、`hooks/useSettings.ts`、`lib/api/settings.ts` 中的 webdav/s3 类型与封装。
- 三处 `const { webdavSync: _, ...rest } = ...` 解构（`FirstRunNoticeDialog.tsx:29`、`UsageScriptModal.tsx:489`、`ProviderForm.tsx:291`）：字段删掉后改为直接使用原对象。
- `utils/providerConfigUtils.ts:19` 注释里提到 WebDAV/S3 的句子顺手更新。
- `tests/components/SettingsDialog.test.tsx`、`tests/msw/*` 中对应 mock/断言。
- i18n：实测约 166 个 key（`settings.webdavSync.*` 74、`settings.s3Sync.*` 88、`settings.syncType.*` 2、`settings.advanced` 下 2 个），四语言同步删。**不是**上一版说的约 80 个。

**必须保留**：本地导入/导出（`ImportExportSection`）、本地备份（`BackupListSection`、`database/backup.rs`）、导出格式不变。

**必须补的测试**：一份含 `webdavSync`（带密码）、`s3Sync`、`webdavBackup` 字段的老 settings.json 能正常加载，其他字段值不丢。

**验证**：门禁 + 冒烟 1、8。

**提交**：`trim(batch-3): 4.2 remove WebDAV and S3 cloud sync`

---

### §4.5 Universal Provider —— 砍

已核实：路由层不读 universal；它只是把一条记录"同步"成各应用下的普通供应商（`universal-claude-<id>` 等）。

**后端删除**
- `services/provider/mod.rs`：**受控例外** 5678–5812（"统一供应商服务方法"注释起到文件末尾）。注意其中的 `delete_universal` 会连带删子供应商——整段删掉后这个行为也就没了，正合"子供应商原样保留"的要求。
- `commands/provider.rs`：**受控例外** 903–985（从 `use crate::provider::UniversalProvider;` 到 `sync_universal_provider` 结束）。**892–901 的 `update_providers_sort_order` 不能动。**
- `lib.rs` 1359–1363 五条命令注册。
- `provider.rs`：702–994 的 `UniversalProviderApps` / `UniversalProviderModels` / `UniversalProvider` 及 `to_*_provider`；测试模块 1001 行 import 里去掉 `UniversalProvider`；1313–~1535 的 9 个 `universal_*` 测试删（属于被砍功能）。
- `database/dao/universal_providers.rs` 删、`dao/mod.rs:14` 删。**表保留，schema 不动。**

**前端删除**
- `src/components/universal/**`（4 个文件）、`src/config/universalProviderPresets.ts`。
- `AddProviderDialog.tsx`（8、97 行一带的 universal 处理）、`ProviderPresetSelector.tsx`、`ProviderForm.tsx` 里的 universal 入口。
- `App.tsx`：universal 视图，以及 227 行的 `useTauriEvent("universal-provider-synced", ...)`。
- `lib/api/providers.ts` 138–~176 的 `universalProvidersApi`；`lib/api/index.ts:2` 的导出。
- `types.ts` 572–590 的 `UniversalProvider` / `UniversalProvidersMap`。
- i18n：47 个 key（`universalProvider.*` 46 个 + `provider.tabUniversal`），四语言同步。

**必须保留**：已同步出去的 `universal-*` 子供应商就是普通供应商，**不写任何清理迁移**。

**必须补的测试**（新建 `src-tauri/tests/universal_retirement.rs`，不要改受保护的 `tests/provider_service.rs`）：DB 里同时有一条 `universal_providers` 行和一个 id 为 `universal-claude-x` 的 Claude 供应商时，初始化正常、`ProviderService::list` 返回它、能切换到它、能加入故障转移队列。

**验证**：门禁 + 冒烟 7。

**提交**：`trim(batch-3): 4.5 remove Universal Provider`

---

### §4.8 会话日志用量导入 —— 砍

**后端**
- 整文件删：`services/session_usage.rs`、`services/session_usage_gemini.rs`、`services/session_usage_grokbuild.rs`；`services/mod.rs` 删对应三条 `pub mod`。
- **`services/session_usage_codex.rs` 不删，瘦身为"仅供迁移"**：只保留 `reset_codex_usage_on_conn`（305 行起）及其依赖 `is_rollout_filename`（253）、`is_codex_cursor_path`（262）、`sqlite_table_exists`（283）、`sqlite_column_exists`（292），以及只测这几个函数的单测；其余全部删除（包括 `impl Database { reset_codex_usage }`）。文件顶部加注释：`仅为 schema v15→v16 迁移保留，勿在此新增功能`。
  - 这样 `schema.rs:1590` 的调用路径不变，**红线文件 `schema.rs` 零改动**，迁移测试 `migrate_v15_to_v16_resets_only_codex_session_usage` 照常通过。
- `commands/usage.rs`：删 250–300 行的 `sync_session_usage`、`finish_codex_rebuild`、`rebuild_codex_usage`、`get_usage_data_sources`，以及 tests 模块里两个 `codex_rebuild_*` 测试。
- `lib.rs`：
  - **受控例外** 1085–1127 整个会话同步 `spawn` 块替换为下面这段（它位于 1024 行开始的外层启动任务里，`state` 可直接用；**1128 行的 `});` 是外层任务的结尾，不能删**）：
    ```rust
    // 用量费用回填：启动时一次性执行（原随会话日志同步任务执行，trim-plan 4.8）
    let db_for_backfill = state.db.clone();
    tauri::async_runtime::spawn_blocking(move || {
        if let Err(error) = db_for_backfill.backfill_missing_usage_costs() {
            log::warn!("Usage cost startup backfill failed: {error}");
        }
    });
    ```
  - 1350–1352 三条命令注册删除。
- `services/usage_stats.rs` 的测试 `test_effective_usage_dedup_prefers_proxy_for_session_sources`（3421 行起）在 3593 行调用了 `session_usage::get_data_source_breakdown`。那个函数只是对 `proxy_request_logs` 的一段 SQL（`session_usage.rs:605–634`）：把它连同 `DataSourceSummary` 挪进 `usage_stats.rs` 的 `#[cfg(test)]` 区作为测试辅助函数，**断言一条不改**。
- `services/proxy.rs:1988`、`proxy/usage/parser.rs:37` 里提到 session_usage 的注释：红线，原样留着。

**前端**
- **受控例外** `src/components/usage/UsageDashboard.tsx`：删"维护"折叠项（469–~507 的 `AccordionItem value="maintenance"`，里面只有重建 Codex 用量）、509–517 的 `ConfirmDialog`、104–105 的两个 state、150–175 的 `rebuildCodexUsage` 处理函数，以及因此不再使用的 import（如 `DatabaseBackup`、`ConfirmDialog`，删前确认无其他使用）。**本文件其余部分一行不动。**
- `lib/api/usage.ts` 201–212 的 `syncSessionUsage` / `rebuildCodexUsage` / `getDataSourceBreakdown`；`types/usage.ts` 39 行 `SessionSyncResult`、48 行 `DataSourceSummary`（`opencode`/`pi` 等历史数据标签类型保留）。
- i18n：`usage.rebuildCodex.*` 9 个 key。
- `tests/msw/*` 中对应 handler。

**必须保留**：`session_log_sync` / `session_usage_dedup` 两张表及 `database/backup.rs` 93–105 的表清单；`proxy_request_logs` 里 `data_source` 为 `session_log` / `codex_session` / `gemini_session` / `opencode_session` 的历史行；`usage_stats.rs` 中按 `data_source` 过滤、去重、打标签的 SQL；`parser.rs` 的 `SESSION_REQUEST_ID_PREFIX` / `dedup_scope_for_app`。

**已知且接受的能力损失**（写进 CHANGELOG / README）：
- 代理关闭时的请求、Codex 官方订阅请求、Grok Build 官方 OAuth 请求，今后不再计入用量面板。
- 从 schema v16 以前版本直接升级的用户：v15→v16 迁移会清掉旧的 Codex 会话用量，原本靠启动同步重建，现在不再重建。只影响很老的数据，迁移保持原样（第 8 节决策 3）。

**验证**：门禁 + 冒烟 6；启动日志里看得到回填执行（或临时加日志确认一次后删掉）。

**提交**：`trim(batch-3): 4.8 remove session log usage import`

---

### §4.3 自定义用量脚本 —— 砍 JS 执行能力，保留全部内置额度查询（默认方案 B）

**目标一句话**：删掉"在沙箱里执行 JS"的能力和 `rquickjs`；把 NewAPI 模板改写成 Rust 原生查询；`UsageScript` 配置结构、配置界面、所有内置额度查询原样可用。

**先理解现状**
- 7 种模板：`custom` / `general` / `newapi` 走 JS（`usage_script.rs` + `rquickjs`）；`github_copilot` / `token_plan` / `balance` / `official_subscription` 走 Rust 原生（`commands/provider.rs:570–795` 的 `query_provider_usage_inner` 按 `templateType` 分派，末尾兜底走 JS）。
- 模板缺省（`templateType` 为空，老数据和 deeplink 导入都会这样）时，前端推断规则在 `UsageScriptModal.tsx:440–470`：有 `accessToken` 或 `userId` → NewAPI；有 `apiKey` 或 `baseUrl` → General；否则按 URL 识别 coding plan / balance。

**后端**
1. **新增 NewAPI 原生查询**，放在 `services/balance.rs`（非红线），沿用该文件的 HTTP 客户端写法（`crate::proxy::http_client::get()`）。语义与原 JS 模板（`UsageScriptModal.tsx:91–118`）一致：
   - `GET {base_url}/api/user/self`，请求头 `Authorization: Bearer {access_token}`、`New-Api-User: {user_id}`、`User-Agent: cc-switch/1.0`；超时取 `usage_script.timeout`，缺省 10 秒。
   - `base_url`：`usage_script.base_url` 非空则用（trim、去掉末尾 `/`），否则用 `provider.resolve_usage_credentials(app_type).0`（与原 `resolve_script_credentials` 相同的回退）。
   - 安全：只允许 https，loopback 地址除外（与原 `usage_script.rs` 的校验一致）。
   - 成功（`success && data`）：`plan_name = data.group`，`remaining = quota / 500000`，`used = used_quota / 500000`，`total = (quota + used_quota) / 500000`，`unit = "USD"`。否则 `is_valid = false`，`invalid_message = message`。
   - 错误分类沿用 `balance.rs` 的惯例：网络/读体失败是 `Err`（瞬时），HTTP 非 2xx / 解析失败是 `Ok(UsageResult{success:false})`（确定性）。
2. **模板解析**：在 `provider.rs` 给 `UsageScript` 加一个方法，比如 `effective_template()`：`template_type` 非空就用它；为空时有 `access_token` 或 `user_id` → `"newapi"`，否则 → `"general"`（与前端推断一致）。再定义"已移除模板"集合 `{custom, general}`。
3. `provider.rs` 的 `has_usage_script_enabled`：改为 `enabled && 有效模板不在已移除集合中`（名字可以保留以减少改动，doc 注释写清新语义）。这样老的自定义脚本配置会自动变成"未启用"：托盘不再显示、不再自动查询。
4. `commands/provider.rs`（**受控例外**）：
   - `query_provider_usage_inner` 用 `effective_template()` 替代直接读 `template_type`，新增 `newapi` 分支调第 1 步的函数（先检查 `enabled`）。
   - 末尾 JS 兜底（`ProviderService::query_usage(...)`）改为返回 `UsageResult { success: false, error: Some(<本地化的"自定义用量脚本已移除">) }`。
   - 删 `testUsageScript` 命令（795–~822）；`lib.rs:1243` 注销。
   - **不动**：copilot / token_plan / balance / official_subscription 分支、`resolve_coding_plan_credentials`（火山 AK/SK、zenmux）及其测试（1184–1290）。
5. 新增命令 `test_newapi_usage(base_url, access_token, user_id, timeout?)`，放在 `commands/usage.rs`（非红线），供配置界面的"测试"按钮用；`lib.rs` 注册。
6. `services/provider/usage.rs`（**受控例外**）：删 `execute_and_format_usage_result`、`query_usage`、`test_usage_script` 及只测这些的测试；**保留 `validate_usage_script`**（`services/provider/mod.rs:5375` 保存供应商时校验自动查询间隔要用）。`resolve_script_credentials` 若第 1 步复用就留下，否则删。
7. `services/provider/mod.rs`（**受控例外**）：删 5204–5210 的 `query_usage` 和 5214–5239 的 `test_usage_script` 两个包装。
8. 删 `src-tauri/src/usage_script.rs`（728 行）；`lib.rs:36` 删 `mod usage_script;`。
9. `Cargo.toml`：删 `rquickjs` 的**两条**声明（66 行；100 行在 windows aarch64 target 段里）。验证 `rg rquickjs src-tauri/src` 为空。
10. deeplink（`deeplink/provider.rs:268–275`）：**不再解码** `usage_script`，`code` 恒为空字符串，非法 base64 也不报错；`usageEnabled` / `usageApiKey` / `usageBaseUrl` / `usageAccessToken` / `usageUserId` / `usageAutoInterval` 照常落库（带 `usageAccessToken`/`usageUserId` 的中转站一键导入链接会被推断为 NewAPI，继续有效）。`parser.rs` 仍读取该参数，保证老链接不报错。原有断言"脚本被正确解码"之类的测试属于被砍功能，改为断言"被忽略且不报错"，在 PR 里逐条列出；其余 provider 用例全部保留通过。
11. **不动**：`UsageScript` 结构体所有字段（DB 里的 JSON 和老 deeplink 要能反序列化；`code`/`language` 只是不再被执行）；`schema.rs:1213` 的 copilot 模板改名迁移；`usage_script` DB 列。

**前端**
1. `src/config/constants.ts`：`TEMPLATE_TYPES` 保留全部常量（老数据识别要用），新增 `LEGACY_SCRIPT_TEMPLATES = [CUSTOM, GENERAL]` 和一个与后端一致的 `resolveUsageTemplate(script)` / `isUsageQueryActive(script)` 辅助函数。
2. `UsageScriptModal.tsx`（文件名可不改，减少 diff）：
   - 删 CUSTOM / GENERAL 两个模板选项及 55–90 行的预设脚本；删代码编辑器、变量说明、脚本超时等脚本专属 UI。
   - NEW_API 保留 Base URL / Access Token / User ID 输入，不再生成或显示 JS；"测试"按钮改调 `test_newapi_usage`（原 680 行一带的 `usageApi.testScript` 调用）。
   - 打开一个老的 custom/general 配置时：顶部显示一行"自定义用量脚本已移除，请改用下方模板"，模板按原有的 URL 识别规则预选（coding plan → balance → NewAPI）。
   - `NATIVE_USAGE_TEMPLATES` 相关的分支按新模板集合简化。
3. `ProviderCard.tsx:237`：`usage_script?.enabled` 改为 `isUsageQueryActive(...)`，与后端 `has_usage_script_enabled` 新语义一致。
4. `UsageFooter.tsx`：实测没有脚本专属分支（只读 `templateType === "token_plan"` 和自动查询间隔），**不用改**。
5. `DeepLinkImportDialog.tsx`：删 508–535 行一带的脚本正文展示与安全警告，保留用量字段（启用状态、Base URL、Access Token、User ID）的展示；`lib/api/deeplink.ts:40` 的 `usageScript` 字段可保留为可选（后端仍会回传）。
6. `lib/api/usage.ts`：删 `testScript`（39 行一带），新增 `testNewApi`。
7. `lib/query/queries.ts:125` 注释里"JS 脚本"一句更新。
8. i18n：`usageScript.*` 共 86 个 key，删脚本专属的（`templateCustom`、`templateGeneral`、脚本编辑器/变量/超时说明等），保留原生模板和 NewAPI 字段在用的；删 `deeplink.usageScriptCode`、`deeplink.usageScriptWarning`；新增"自定义脚本已移除"提示 key。四语言同步，删前对每个 key 做 `rg` 确认无引用。
9. 测试：`tests/utils/providerMetaUtils.test.ts`、`tests/components/ProviderCard.codexAccount.test.tsx`、`tests/components/DeepLinkImportDialog.test.tsx`、`tests/hooks/useProviderActions.test.tsx` 按新行为调整；只删断言"脚本执行/脚本展示"的用例。

**必须补的测试**
- Rust：`effective_template()` 推断（含模板为空 + 有 accessToken → newapi）；`has_usage_script_enabled` 对 custom/general 返回 false、对 newapi/balance 等返回 true；NewAPI 响应解析（成功 / `success:false` / 缺字段）和 https 校验（https 通过、http 拒绝、http loopback 通过）。`balance.rs` 目前没有测试可参考：把"响应 JSON → `UsageResult`"和"URL 校验"拆成纯函数单测，不需要起 mock 服务器。
- 前端：打开老 custom 配置时显示移除提示；NewAPI 模板保存后 `templateType === "newapi"` 且无脚本代码。

**验证**：门禁；`rg rquickjs src-tauri` 为空；冒烟 6（DeepSeek 余额、Kimi/GLM coding plan、一个 NewAPI 中转站余额都能查到）。

**能力损失**（写进 CHANGELOG）：自定义 JS 用量脚本和"通用"模板移除；已有此类配置自动视为未启用。

**提交**：`trim(batch-3): 4.3 remove JS usage scripts, native NewAPI balance`

---

### §4.4 端点测速 —— 默认暂缓，等仓库主人确认

**为什么暂缓**：`EndpointSpeedTest.tsx` 不只是测速，它是供应商表单里的"候选端点管理"面板：预设里的 191 处 `endpointCandidates`（国内/海外等多条线路）就是在这里挑选，用户还能自己添加端点。路由的健康度和熔断按**供应商**算，不会在同一中转站的多条线路之间挑选，所以"路由已有健康度，测速多余"这个理由不完全成立。它约 850 行、没有额外依赖，要砍还得新开红线例外。

**若仓库主人确认要砍**，完整范围如下（必须一次删干净，不留死数据入口）：
- 后端：`services/speedtest.rs`；`services/mod.rs:18,35`；`lib.rs:61` 的 `SpeedtestService` import 与 1256–1260 注册；`commands/provider.rs:10` import、833–892 的 `test_api_endpoints` 和 4 个自定义端点命令（**受控例外**）；`services/provider/endpoints.rs` 及 `services/provider/mod.rs` 中对应包装（**受控例外**）。`ProviderMeta.custom_endpoints` 字段保留（老数据反序列化），DB 不动。
- 前端：`forms/EndpointSpeedTest.tsx`、`forms/hooks/useSpeedTestEndpoints.ts`；在 `ClaudeFormFields` / `CodexFormFields` / `GeminiFormFields` / `GrokBuildProviderForm` / `ProviderForm` / `AddProviderDialog` 里的挂载；`lib/api/vscode.ts` 中 5 个端点封装（保留同文件里的导入导出、文件对话框等封装）；`types.ts` 中的 `CustomEndpoint` / `EndpointCandidate`；`utils/providerMetaUtils.ts` 的自定义端点辅助函数；`src/config/*` 预设里的 `endpointCandidates`；对应 i18n。
- 提交：`trim(batch-3): 4.4 remove endpoint speed test and custom endpoints`

---

## 5. 每节清理清单（逐条勾）

- [ ] i18n：删本节 key，四语言 key 集合一致（第 3 节脚本）
- [ ] `src/lib/api/*.ts`、`src/lib/query/*.ts`、`src/types*.ts`：删对应封装和类型
- [ ] `lib.rs` 的 `generate_handler!`：删对应命令；正反两向 invoke 扫描都干净
- [ ] `Cargo.toml` / `package.json`：只删确认无其他引用的依赖（4.2 删 `zip`，4.3 删 `rquickjs`，4.1-fix 加回 `winreg`）
- [ ] `tests/integration/App.test.tsx`、`tests/msw/handlers.ts`、`tests/msw/state.ts` 同步清理
- [ ] `README*.md`、`docs/`：删被砍功能的说明
- [ ] `tauri.conf.json` / capabilities：删只服务被砍功能的权限（实测目前没有 webdav/s3 专属权限，确认一下即可）
- [ ] 提交正文写清受控例外和删除的测试

**batch-2 遗留的退役应用 i18n 孤儿 key**：在最后一节完成后统一清一次。判断标准是"代码里没有引用"，**不要**按名字里有 opencode/pi 删——`providerForm.partnerPromotion.opencode_go` 等 OpenCode Zen/Go 供应商预设文案要保留。做法：对每个候选 key 跑 `rg -F '<key 末段>' src`，无引用才删。

---

## 6. 手工冒烟（整批合并前，`pnpm dev`）

1. 用一份**上游 cc-switch 旧版本数据目录**（含 skills/mcp/prompts/profiles、opencode/openclaw/hermes/pi 供应商、universal 供应商、WebDAV/S3 同步配置、会话日志导入的历史用量）启动：不崩、无报错弹窗、供应商列表正常；`~/.config/opencode`、`~/.openclaw` 等退役应用配置文件修改时间不变。
2. 添加 2 个 Claude 供应商 → 开代理 → 故障转移队列生效 → 让一家失败，观察切到另一家。
3. 配置全局降级阶梯，健康度面板有数据。
4. Codex 官方订阅登录 → 切第三方 → 切回官方，订阅仍可用（`~/.codex/auth.json` 未被污染）。
5. 通过 `ccswitch://` 链接导入一个供应商；再导入一个带 `usageScript` + `usageAccessToken` + `usageUserId` 的中转站链接：不报错，导入后 NewAPI 余额能查。
6. 用量面板有请求记录；旧数据里会话日志导入的历史用量仍显示；**DeepSeek 余额、Kimi/GLM coding plan、Copilot、NewAPI 中转站余额都能查**；一个老的自定义脚本配置显示为未启用、不报错。
7. 原 universal 同步出来的 `universal-claude-*` 供应商仍在列表中，可切换、可进故障转移队列。
8. 本地导出 → 导入一次；老导出文件能导入；备份恢复正常。
9. 设一个冲突环境变量启动，出现只读冲突横幅。

## 7. Definition of Done

**每节**
- [ ] 第 3 节门禁全部实跑通过（数字来自真实输出）
- [ ] 正反两向 invoke 扫描干净
- [ ] i18n 四语言一致
- [ ] 红线 diff 只含第 2.2 节列出的条目，且已写进提交正文
- [ ] 删除的测试都属于被砍功能；无掏空测试（不许改成重复断言或 `Ok(false)` 桩）；测试数量变化能逐项解释
- [ ] 一个 ASCII 提交信息，工作区干净

**整批**
- [ ] 冒烟 1–9 全过
- [ ] CHANGELOG / README 记录 4.2、4.3、4.8 的能力损失
- [ ] 累计 diff / 文件数 / 依赖增减报告，**对比 `main`**
- [ ] 一次独立只读 review：审 `main..HEAD`，逐条核对红线、受控例外、测试诚实性

---

## 8. 待仓库主人确认的决策（本文已按默认值编写）

| # | 问题 | 默认（本文写法） | 备选 |
|---|---|---|---|
| 1 | §4.3：NewAPI 中转站余额怎么办 | **B**：删 JS 引擎，NewAPI 改写为 Rust 原生（约 60–100 行），自定义/通用脚本移除 | **A** 整节不砍（跳过 §4.3）；**C** 按原计划砍，NewAPI 也一起失效（§4.3 去掉第 1、5 步，`newapi` 也并入"已移除模板"集合） |
| 2 | §4.4：端点测速/候选端点管理砍不砍 | **暂不砍** | 砍：按 §4.4 的完整范围执行 |
| 3 | §4.8：从 v16 以前版本升级的用户会丢失旧 Codex 会话用量 | **接受**，迁移保持原样 | 不接受：需要改迁移（红线），另议 |

决策 1、2 未确认前，先做 §4.1-fix → §4.2 → §4.5 → §4.8，这四节与决策无关。

---

*任何一条红线改动拿不准——停下问人，不要改路由去迁就编译。*
