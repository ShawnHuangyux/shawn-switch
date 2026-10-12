# cc-switch 极简版 · 剩余工作方案（v5：出包安装与后续）

> 生成：2026-10-12，基于 `trim/batch-3-power-features` @ `aebaf523` 实测。
> 承接 `docs/trim-plan-v4-minimal.md`：v4 的 S1–S8 已全部完成，本文只覆盖**剩余工作**。红线、门禁、提交规范沿用 v4 第 2、3 节。
> 本文是方案，执行人按节推进；凡标注"需仓库主人确认"的项，先问再做。

---

## 0. 现状（2026-10-12 实测）

**代码**
- 分支 `trim/batch-3-power-features`，HEAD `aebaf523`，工作区干净。相对 `main`（`455e3c57`）领先 34 个提交、落后 0 个，可以直接快进合并。
- v4 提交：`d9bd149c` S1 → `e9e89663` S2 → `0624a119` S3 → `d92d9590` S4 → `0e572e7d` S5 → `df0506c3` S6 → `d0204d6e` S7 → `aebaf523` S8。版本号 3.91.0。
- 门禁（HEAD 实跑）：typecheck 0；vitest 77 文件 / 477 用例；format:check 通过；clippy `-D warnings` 通过；cargo test lib 1983 + 集成 110，共 2093 通过 / 0 失败；i18n（en/zh）一致；死文件扫描为空；反向 invoke 扫描 19 项（开工前 20 项）。

**v4 执行中与方案不一致的地方**（已写进各节提交正文，这里只列结论）
1. S1 按仓库主人选择"只退役入口"：`active()` 去掉 Gemini/Grok，新增 `AppType::is_managed()`；`is_retired()` 不变，服务层与受保护测试仍走 Gemini/Grok 分支。
2. S2 保留了 `UsageScript`、`ProviderMeta.usage_script`、`resolve_usage_credentials`（红线 `services/provider/mod.rs` 仍在用）。老数据里的 `usage_script` 保存时会原样保留，不会被丢弃。
3. `utils/grokBuildConfig.ts` 保留（红线 `modelFallbackHelpers.ts` 依赖）。
4. S4 保留了归在 third_party 下的托管 OAuth 预设（Copilot / Codex OAuth / xAI OAuth）；xAI API-key、Azure OpenAI、Gemini Native 按分类删除。

**本机数据快照**（只读查询，冒烟时对照用）
- `~/.cc-switch/cc-switch.db`：schema v19；所有应用 `live_takeover_active = 0`。
- 供应商：claude 2（default、Claude Official）、claude-desktop 1、codex 3（AI Hub、OpenAI Official、DeepSeek）、gemini 1、hermes 1。AI Hub 在故障转移队列里，且开启了模型降级。
- `proxy_request_logs` 共 **4568** 行，最后一条写于 2026-09-21 16:16。
- `settings.json`：`language = "zh"`；`visibleApps` 里 **claude 与 claude-desktop 是隐藏的**，只有 codex 可见。还有 `usageConfirmed` 等已删字段，新版会忽略。
- 已安装 `/Applications/CC Switch.app` 为本 fork 3.90.0（ad-hoc 签名，可执行文件 `Contents/MacOS/cc-switch`）；另有 `/Applications/CC Switch 3.16.5.app.bak`（上游旧版）。
- 应用没有使用钥匙串，替换安装不会因为签名变化丢凭据。

---

## 1. 工作总览

| 节 | 内容 | 性质 | 是否需要先问 |
|---|---|---|---|
| R1 | 出包前复核 | 必做 | 否 |
| R2 | 合并到本地 main + 防误推设置 | 必做 | 否（不推送任何远端） |
| R3 | 备份 | 必做 | 否 |
| R4 | 打包 | 必做 | 否 |
| R5 | 安装 | 必做 | 是：会替换 `/Applications/CC Switch.app`，需要仓库主人先退出旧版 |
| R6 | 冒烟（在真实数据上） | 必做 | 涉及导入测试供应商、开关代理，按步骤做完要清理 |
| R7 | 记录结果 / 回滚预案 | 必做 | 回滚时才需要 |
| H1 | 仓库卫生（非代码文件） | 可选 | 是 |
| D1–D6 | 深度瘦身（涉及红线） | 可选 | 是，逐项拍板 |
| M | 长期维护规则 | 约定 | — |

---

## R1 出包前复核

```bash
cd /Users/huangshawn/Downloads/代码/cc-switch-project/cc-switch
git status --short                      # 必须为空
git log --oneline -1                    # 应为 aebaf523（或之后只多了文档提交）
pnpm typecheck && pnpm vitest run && pnpm format:check
cd src-tauri && cargo clippy --all-targets -- -D warnings && cargo test --all-targets
```

```bash
sqlite3 -readonly ~/.cc-switch/cc-switch.db "SELECT app_type, live_takeover_active FROM proxy_config;"
```

四行都必须是 0。若有 1：先在当前 3.90.0 里关掉该应用的代理接管，再继续。

---

## R2 合并到本地 main（不推送）

```bash
git checkout main
git merge --ff-only trim/batch-3-power-features
git log --oneline -1                    # 应等于 trim 分支 HEAD
```

**防误操作（建议一并做，一次性）**：本地 `main` 目前跟踪上游 `origin/main`（上游已领先 483+ 个提交）。

```bash
git branch --unset-upstream main
git remote set-url --push origin DISABLED
```

- 第一条：之后在 main 上执行 `git pull` 不会再自动拉上游。
- 第二条：任何 `git push origin` 都会失败（fetch 不受影响，仍可 `git fetch origin` 查看上游）。
- 如需云端备份：另建私有仓库，`git remote add fork <私有仓库地址>` 后推到 `fork`。

---

## R3 备份（冒烟和安装都会改写真实配置）

```bash
STAMP=$(date +%Y%m%d-%H%M%S)
mkdir -p ~/cc-switch-backup-$STAMP
cp -a ~/.cc-switch ~/.claude ~/.codex ~/cc-switch-backup-$STAMP/ 2>/dev/null
cp -a ~/.claude.json ~/cc-switch-backup-$STAMP/ 2>/dev/null
cp -a "/Applications/CC Switch.app" ~/cc-switch-backup-$STAMP/
ls -la ~/cc-switch-backup-$STAMP
```

`~/.claude.json` 存放 Claude Code 的 MCP 与插件状态，v4 方案漏了，这里补上。确认备份目录里 `.cc-switch/cc-switch.db` 的大小与原文件一致。

---

## R4 打包

```bash
cd /Users/huangshawn/Downloads/代码/cc-switch-project/cc-switch
pnpm install --frozen-lockfile
pnpm build
```

- 产物：`src-tauri/target/release/bundle/macos/CC Switch.app` 和 `bundle/dmg/*.dmg`。
- 已关闭 updater 产物（`createUpdaterArtifacts=false`），不需要签名私钥；产物与当前安装版一样是 ad-hoc 签名，本机自用不涉及公证。
- 若 DMG 这一步失败（`bundle_dmg.sh` 需要 Finder/AppleScript 权限，常见于无界面环境），只要 `.app` 生成了就可以继续，或改用 `pnpm tauri build --bundles app` 只出 `.app`。
- 核对版本：

```bash
defaults read "src-tauri/target/release/bundle/macos/CC Switch.app/Contents/Info.plist" CFBundleShortVersionString
```

应为 3.91.0。

---

## R5 安装（需仓库主人操作或确认）

1. 退出正在运行的 CC Switch：托盘菜单 → 退出。确认进程已不在：`pgrep -fl "CC Switch.app"` 无输出。
2. 替换：

```bash
rm -rf "/Applications/CC Switch.app"
cp -a "src-tauri/target/release/bundle/macos/CC Switch.app" /Applications/
```

（或用 Finder 拖拽替换。R3 已备份旧版，可随时回滚。）

3. 启动新版。identifier 和数据目录不变，直接沿用 `~/.cc-switch`（schema v19，无迁移）。
4. **在新包装好之前**，不要点 3.90.0 里的任何"更新"提示。

---

## R6 冒烟（安装后在真实数据上逐项确认）

**先做一步准备**：本机 `visibleApps` 隐藏了 Claude 与 Claude Desktop。到「设置 → 通用 → 主页面显示」把两者打开，否则第 1、2、5 项看不到对应页签和托盘分区。冒烟结束后按需改回。

| # | 检查项 | 预期 |
|---|---|---|
| 1 | 启动 | 不崩、无报错弹窗；主界面页签只有 Claude Code / Claude Desktop / Codex；Claude 2 个、Claude Desktop 1 个、Codex 3 个供应商；Gemini、Hermes 供应商不出现；`~/.gemini` 修改时间不变（`stat -f %Sm ~/.gemini` 安装前后对比） |
| 2 | Claude 路由 | 开代理 → 故障转移队列可编辑 → 让一家失败，请求切到另一家 |
| 3 | Codex 降级 | 现有降级链（glm-5.4 → glm-5.6 → deepseek-v4-flash）生效；AI Hub 卡片下方的模型降级健康度面板有数据 |
| 4 | Codex 订阅 | 官方订阅登录 → 切第三方（AI Hub / DeepSeek）→ 切回 OpenAI Official，订阅仍可用；`~/.codex/auth.json` 没有混入第三方 key（第三方 key 只应出现在 `config.toml` 的 `experimental_bearer_token`） |
| 5 | Claude Desktop | 路由开关可正常开/关 |
| 6 | 链接导入 | 见下方命令：普通导入成功；带 `usage*` 参数的链接导入成功且对话框没有用量区块；`app=gemini` 提示"该应用已退役" |
| 7 | 连通性检查 | 第三方卡片上的测试按钮可用；配置面板在「设置 → 高级」 |
| 8 | 端点测速 | 添加/编辑非官方 Claude 或 Codex 供应商时，端点测速面板可用 |
| 9 | 导入导出与备份 | 「设置 → 高级」本地导出 → 再导入一次成功；备份列表可见并能列出 `~/.cc-switch/backups/` 下的文件 |
| 10 | 环境变量横幅 | 见下方命令：出现**一条**只读冲突横幅，没有删除按钮 |
| 11 | 去掉的东西都不在 | 设置页签只有 通用/路由/认证/高级/关于；没有"用量"、没有检查更新；语言只有 简体中文 / English；关于页只有名称、版本号（v3.91.0）、便携版标记；托盘：顶部只有"打开主界面"，没有 Gemini/Grok 分区、没有用量后缀、没有官网菜单；添加供应商时预设只剩官方厂商 + 托管 OAuth + "自定义"，没有星标/心形徽章和推广文案 |
| 12 | 请求日志仍在记录 | 开代理发几次请求后执行下方命令，行数应大于 4568，`MAX(created_at)` 为当天 |

**第 6 项命令**（每条在终端执行，应用会弹出导入确认框）：

```bash
open 'ccswitch://v1/import?resource=provider&app=claude&name=Smoke%20Test%20A&endpoint=https%3A%2F%2Fapi.example.com&apiKey=sk-smoke-a'
```

```bash
open 'ccswitch://v1/import?resource=provider&app=codex&name=Smoke%20Test%20B&endpoint=https%3A%2F%2Fapi.example.com%2Fv1&apiKey=sk-smoke-b&usageEnabled=true&usageAccessToken=tok&usageUserId=42'
```

```bash
open 'ccswitch://v1/import?resource=provider&app=gemini&name=Smoke%20Test%20C&endpoint=https%3A%2F%2Fapi.example.com&apiKey=sk-smoke-c'
```

做完后在界面里**删掉 Smoke Test A / B 两个测试供应商**（不要切换到它们）。

**第 10 项命令**：先完全退出 CC Switch（单实例插件会把新启动转给已运行的实例，环境变量就带不进去），然后：

```bash
ANTHROPIC_BASE_URL=http://example.invalid "/Applications/CC Switch.app/Contents/MacOS/cc-switch"
```

看到横幅后关闭应用，再从 Dock / 启动台正常启动一次，横幅不应再出现。

**第 12 项命令**：

```bash
sqlite3 -readonly ~/.cc-switch/cc-switch.db "SELECT COUNT(*), datetime(MAX(created_at),'unixepoch','localtime') FROM proxy_request_logs;"
```

---

## R7 记录结果与回滚预案

**记录**：在本文末尾"附录：执行记录"里逐项写 ✅/❌、日期、异常现象，单独提交：`docs(trim): v5 release smoke results`。

**回滚**（任何一项严重失败时）：

1. 退出新版。
2. 恢复旧版应用：

```bash
rm -rf "/Applications/CC Switch.app"
cp -a ~/cc-switch-backup-<STAMP>/"CC Switch.app" /Applications/
```

3. 若数据被改坏：先把当前目录改名保留现场，再恢复备份：

```bash
mv ~/.cc-switch ~/.cc-switch.broken-$(date +%s)
cp -a ~/cc-switch-backup-<STAMP>/.cc-switch ~/
```

`~/.claude`、`~/.codex`、`~/.claude.json` 同理。

4. 代码侧不用回滚 main：问题修在 trim 分支上，重新走 R1–R6 即可。只有确定要放弃这次合并时，才执行 `git branch -f main 455e3c57`（需仓库主人确认）。

---

## H1 仓库卫生（可选，非代码，需仓库主人确认后做）

这些文件不影响构建，都是上游的发布/社区设施，个人自用版用不到。建议一个提交：`trim(min): H1 remove upstream release and community files`。

| 路径 | 理由 | 建议 |
|---|---|---|
| `scripts/generate-download-manifest.mjs`、`scripts/rewrite-updater-manifest.mjs` | 给 ccswitch.io 下载页和 R2 updater 镜像用，S5 后已无用途 | 删 |
| `flatpak/` | Linux Flatpak 发布清单，含上游地址 | 删 |
| `.github/ISSUE_TEMPLATE/`、`CODEOWNERS`、`pull_request_template.md`、`dependabot.yml` | 上游协作流程，含上游链接 | 删 |
| `CONTRIBUTING.md`、`CODE_OF_CONDUCT.md`、`SECURITY.md`、`SUPPORT.md` | 上游社区文档，含上游链接 | 删 |
| `.github/workflows/ci.yml` | 本仓库没有 GitHub 远端，不会运行 | 保留：等于门禁清单的文档，以后建私有仓库还能用 |
| `deplink.html` | 深链接测试页，21 条链接里含已退役应用 | **R6 做完后**再决定：删，或只保留 Claude/Codex 的用例 |
| `docs/trim-baseline/` | batch-3 的门禁日志快照 | 可删；想留历史就保留 |
| `src-tauri/wix/` | Windows 安装包模板，`tauri.conf.json` 引用了它 | 保留（删了要同步改配置，收益小） |

做完跑一次 R1 的门禁，确认构建不受影响。

---

## D 深度瘦身（可选，涉及红线，逐项由仓库主人拍板）

v4 为了不碰红线，留下了一些"能用但已经没有入口"的代码。下面每项都要**先解锁对应红线文件**，并按 v4 第 2 节的写法补一条受控例外。建议一项一个提交、做完跑全套门禁。

### D1 Gemini CLI / Grok Build 后端彻底移除
- **现状**：`gemini_config.rs`、`grok_config.rs`、`gemini_mcp.rs`、`mcp/gemini.rs`、`mcp/grokbuild.rs`、`services/provider/{mod,live}.rs` 里的 Gemini/Grok 分支、`services/config.rs::sync_current_providers_to_live` 里的两次调用、`providers_seed.rs` 的两个官方种子、`commands/provider.rs` 里已注销但未删除的 `ensure_grokbuild_official_provider`，都还在。
- **要动的红线**：`services/provider/**`、`services/proxy.rs`、`proxy/providers/codex.rs`（用 `grok_config` 解析 Grok 形态的 Codex 配置）、`commands/provider.rs`；以及受保护测试 `tests/provider_service.rs`（3 个 Gemini 用例）、`tests/provider_commands.rs`（1 个 Grok 用例）。
- **不能删**：`proxy/providers/transform_gemini.rs` 等协议转换（Claude 供应商的 `gemini_native` 上游格式在用）；`proxy/providers/codex.rs` 里 Grok 形态 Codex TOML 的解析。
- **做法**：先把 Gemini/GrokBuild 并入 `is_retired()`（同时把 `is_additive_mode()` 改成显式列出原来 4 个应用），把受保护测试改成断言"已退役"，再逐个删模块，由编译器指路。
- **工作量**：中等偏大，约 1–2 天，风险集中在 Codex 的 Grok 形态解析。

### D2 用量脚本遗留结构移除
- **现状**：`provider.rs` 的 `UsageScript`、`ProviderMeta.usage_script`、`resolve_usage_credentials`，以及 `services/provider/mod.rs` 的 `normalize_usage_script_credential_overrides` 和 9 处测试引用。
- **做法**：删规整函数与两处调用（add/update），改写或删除相关测试，再删结构体与字段（`ProviderMeta` 无 `deny_unknown_fields`，老数据会被忽略）。
- **注意**：`resolve_usage_credentials` 还被 `services/provider/mod.rs` 的 Codex 凭据测试使用（418、473 行附近），需要一起处理。

### D3 成本相关的残留入口（先决定"还要不要算费用"）
- **现状**：用量面板已删，但供应商表单「高级」里仍有"成本倍率 / 计费模型来源"两个字段；`lib/api/proxy.ts` 里 `get/set_default_cost_multiplier`、`get/set_pricing_model_source` 四个前端封装已无调用方，对应后端命令仍注册在 `commands/proxy.rs`（红线）。代理仍在按定价表给每条日志算费用。
- **选项 A（推荐）**：保留后端计费（不动红线 logger，以后想恢复面板时数据是准的），只删前端表单里这两个字段和四个无人调用的封装。
- **选项 B**：连同四个后端命令一起删（需解锁 `commands/proxy.rs`）。
- **选项 C**：都不动。

### D4 反向扫描剩余 19 项逐个核实
`enter_lightweight_mode`、`exit_lightweight_mode`、`get_claude_config_status`、`get_claude_plugin_status`、`get_config_status`、`get_copilot_optimizer_config`、`set_copilot_optimizer_config`、`get_init_error`、`get_proxy_config`、`update_proxy_config`、`import_from_deeplink`、`is_claude_plugin_applied`、`read_claude_plugin_config`、`is_lightweight_mode`、`is_live_takeover_active`、`is_proxy_running`、`open_zip_file_dialog`、`remove_provider_from_live_config`、`switch_proxy_provider`。

这些是 trim 开工前就存在的项，可能被托盘、后端内部或测试使用。逐个 `rg` 确认无调用后再删注册；`open_zip_file_dialog` 疑似 batch-1 Skills 遗留，最可能可删。代理相关的几项在红线 `commands/proxy.rs` 里，需要单独确认。

### D5 前端类型与上游遗留文案
- `AppId` 仍含 `gemini`、`grokbuild`（红线 `ProxyPanel.tsx` 的 Gemini/Grok 队列分组在用）；做完 D1 后可一起收窄。
- 约 234 个上游遗留的 i18n 孤儿 key（`main` 上就存在，v4 按约定没动），可以一次性清掉。用 v4 附录的孤儿脚本跑出清单，人工排除动态拼接的 key（目前只有 `proxy.modelFallback.validation.*`、`settings.advanced.logConfig.levels.*` 两处）。

### D6 删除上游旧版应用
`/Applications/CC Switch 3.16.5.app.bak` 是上游旧版，留着有误运行的风险。R6 全部通过后可删，由仓库主人决定。

---

## M 长期维护规则（约定，不需要执行）

1. **不整体合并上游**。只按需 cherry-pick 与路由相关的修复（如 `fix(proxy)`、`fix(codex)`），每次 cherry-pick 后跑 R1 的全套门禁；冲突落在已删除文件上时直接放弃该提交。
2. **数据库**：本 fork 的 schema v19 与上游同编号版本含义不同。任何上游版本都不能打开 `~/.cc-switch`；新增迁移要从 v19 往上编号。
3. **出新包**：改代码 → 门禁 → 本地 main 快进 → R3–R6。版本号三处同步（`package.json`、`src-tauri/tauri.conf.json`、`src-tauri/Cargo.toml`），再 `cargo check` 更新 `Cargo.lock`。
4. **红线清单**以 v4 第 2 节为准；D 节任何一项落地后，在这里补一行说明哪些红线已解锁。

---

## Definition of Done（本文必做部分）

- [ ] R1 门禁全部实跑通过，接管状态全为 0
- [ ] R2 本地 main 快进到 trim 分支 HEAD；未向 `origin` 推送；（建议）已执行防误推设置
- [ ] R3 备份目录完整
- [ ] R4 产物版本为 3.91.0
- [ ] R5 安装完成并能正常启动
- [ ] R6 冒烟 1–12 全部通过，测试供应商已删除
- [ ] R7 结果已记录并提交

---

## 附录：执行记录

| 项 | 结果 | 日期 | 备注 |
|---|---|---|---|
| R1 | | | |
| R2 | | | |
| R3 | | | |
| R4 | | | |
| R5 | | | |
| R6-1 … R6-12 | | | |

### 深度瘦身执行记录（2026-10-12）

仓库主人已选择 D1、D2、D3-A、D4、D5；H1 不执行。此次范围为代码精简，R2–R7 安装发布流程尚未执行。

| 项目 | 结果 | 说明 |
|---|---|---|
| D2 | 完成，`10538a10` | 删除用量脚本遗留结构、凭据规整及 15 个专用测试；历史 JSON 的未知字段可正常忽略 |
| D3-A | 完成，`a29b2265` | 删除成本表单和 4 个前端封装；保留后端计费及已有 meta 值 |
| D4 | 完成，`29bd4f24` | 19 项核实后删除 18 个无调用命令；`get_init_error` 是跨行 invoke 误报 |
| D1 | 完成，`57ddab9c` | Gemini/Grok 客户端正式退役，配置、MCP、官方种子、提示词自动导入、启动恢复及专属 HTTP 路由移除；历史数据及应用枚举保留 |
| D5 | 完成，`4b7fd7e1` | AppId 收窄为 3 个应用；每种语言删除 225 个孤儿 key，en/zh 各剩 859 个 |

**本轮受控例外及保留边界**

- D1 解锁 `services/provider/{mod,live}.rs`、`services/proxy.rs`、`commands/provider.rs` 的退役客户端管理分支，以及相应受保护集成测试。测试改为拒绝操作、跳过导入及不触碰旧目录，而非继续断言旧客户端可用。
- `proxy/{server,handlers}.rs` 仅移除退役客户端入口及其专用请求处理器；`handler_context.rs` 对保留的协议辅助函数增加死代码说明。启动恢复列表仅含 Claude/Codex。
- `grok_config.rs` 保留供 Codex 使用的只读 TOML 提取函数及凭据隔离测试；`proxy/providers/codex.rs`、Gemini 上游协议转换逻辑未修改。
- D5 解锁前端代理组件中退役队列分组及类型收窄相关分支；保留降级算法和 Grok 形态 Codex 配置解析。
- D2/D4 的命令及服务层例外详见对应提交正文。
- `database/schema.rs`、迁移与历史字段不变；不删除真实用户数据。恢复/停止流程只清理已处理应用的备份，保留退役客户端的历史恢复数据。

**验证与限制**

- TypeScript typecheck、前端构建、Vitest 79 文件 / 484 用例、Prettier 检查通过。
- 正向 invoke 扫描无悬空调用；反向仅剩 D3-A 明确保留的 4 个成本命令。en/zh 键集合一致；动态翻译键及占位符有回归测试。
- Rust Clippy `--all-targets -- -D warnings` 通过。Rust 全套 1931 个库测试 + 107 个集成测试通过，2 个原有测试忽略；代理测试需要本机临时端口，沙箱内禁止绑定时已在沙箱外复跑。
- 覆盖率工具缺少 `@vitest/coverage-v8`，未取得覆盖率数字，不能宣称达到 80%；未执行安装后真实数据 E2E/冒烟。
- 依赖审计发现历史告警（3 critical、21 high、17 moderate、4 low），包括 Vitest 2.1.9 / Tinypool 1.1.1 开发依赖。独立安全审查未发现本轮新增利用链或正式应用运行依赖；本轮不跨版本升级，需另行修复并验证兼容性。审计不记为通过。
- 本机 pnpm 自动切换 10.12.3 时因 registry 拉取/签名验证失败；前端门禁使用已安装的本地 TypeScript、Vitest、Prettier、Vite CLI 执行，没有更改包管理器安全设置。
