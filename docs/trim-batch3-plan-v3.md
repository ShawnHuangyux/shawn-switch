# cc-switch 精简 · 第三批收尾执行方案（v3）

> 生成：2026-10-10，基于 `trim/batch-3-power-features` @ `b68ffd42` 实测。
> 本文只覆盖**剩余工作**；已完成部分的规格见 `docs/trim-batch3-plan-v2.md`。红线、受控例外、门禁、提交规范**沿用 v2 第 2、3 节**，本文只写变化。
> 背景与总原则：`docs/trim-plan.md`。

---

## 0. 现状

| 节 | 状态 | 提交 |
|---|---|---|
| batch-1 管理台 / batch-2 退役 4 个应用 / §4.1 CLI 安装器 | 已完成 | 见 `git log main..HEAD` |
| §4.1-fix 只读环境变量冲突横幅 | 已完成 | `c2817dc9` |
| §4.2 云同步 | 已完成 | `1b6126b1` |
| §4.5 Universal Provider | 已完成 | `97e6e481` |
| §4.8 会话日志用量导入 | 已完成 | `0d92c8a1` |
| review 修复 | 已完成 | `b68ffd42` |
| **§4.3 用量脚本** | **待决策 1 后执行** | — |
| **§4.4 端点测速** | **默认不做**（决策 2） | — |
| 收尾：i18n、CHANGELOG、冒烟、独立 review、合并 | 待做 | — |

**门禁（HEAD `b68ffd42` 实测）**：typecheck 0 错误；vitest 98 文件 / 627 用例；format 通过；clippy 通过；cargo test lib 2099 passed / 2 ignored，含集成套件共 2209 passed / 0 failed；悬空 invoke 只有已知误报 `update_tray_menu`；反向扫描 20 个预存项；四语言 key 一致。
相对 `main`：24 个提交，332 文件，+1,915 / −112,693。

### 0.1 review 结论（`b68ffd42` 已修）

已完成的四节总体质量好：受控例外全部在清单内、提交正文齐全、测试增减可逐项解释。修了这些：

1. **Bug**：§4.1-fix 把 `App.tsx` 里的新增代码粘贴了两遍——启动检测、切应用检测各跑两次，横幅挂载两次，有冲突时会出现**两条一样的横幅**。已删重复。
2. 恢复的横幅丢了原版的来源标签（用户/系统注册表、进程环境），直接显示原始路径，导致 3 个 `env.source.*` key 无人引用。已按 main 原版恢复 `getSourceDescription`，补了测试。
3. §4.8 用 `#[allow(dead_code)]` 保住了 9 个"会话导入写入前去重"的函数。这是 v2 写法有歧义：v2 说"保留按 data_source 过滤/去重的 SQL"，本意是**读取侧**的展示过滤（`effective_usage_log_filter` 等），不是导入侧的写入去重。已删这 9 个函数和只测它们的 2 个测试。
4. 孤儿 key `provider.tabProvider`（§4.5 遗留）已删；`lib.rs` 里 `check_env_conflicts` 注册位置的注释错位已修。

**保留未动**：`proxy/usage/calculator.rs` 的一行 `#[allow(dead_code)]`（§4.8 引入，红线文件、仅属性，接受）。

**给执行者的两条流程提醒**：
- 提交前看一遍 `git diff --cached`。重复粘贴这类问题门禁抓不到（没有 App 级测试）。
- v2 规定"红线文件出现清单外改动 → 停下问人"。`calculator.rs` 那一行是先改后报，这次接受，以后照规定先问。

### 0.2 v2 里的一处错误（已由执行者正确处理，记录在案）

v2 写"保留 `database/backup.rs` 93–105 的表清单"。实际那是云同步专用的跳过/保留清单，§4.2 删掉它是对的；本地导出通过 `sqlite_master` 遍历全部表（`backup.rs:691`），`session_log_sync` / `session_usage_dedup` 仍会被导出和还原。

---

## 1. 待仓库主人确认的决策

| # | 问题 | 默认（本文写法） | 备选 |
|---|---|---|---|
| 1 | §4.3：NewAPI 中转站余额怎么办 | **B**：删 JS 引擎，NewAPI 改写为 Rust 原生 | A 整节不砍；C 连 NewAPI 一起失效 |
| 2 | §4.4：端点测速 / 候选端点管理 | **不砍** | 砍，按第 3 节范围 |
| 4 | **上游同步与发布位置**（新增，见第 6 节） | 硬分叉，只按需 cherry-pick 上游修复；加自己 fork 的 remote，`main` 改为跟踪它 | 继续定期合并上游（精简后冲突会非常多） |

决策 3（§4.8 老数据）已按默认接受并写进 CHANGELOG。

**决策 4 的背景**：`origin` 指向的是**上游** `farion1231/cc-switch`，本地 `main` 跟踪 `origin/main`，而且上游已经比本地 `main` 多出 483 个提交；本仓库**没有**仓库主人自己 fork 的 remote。所以：
- **禁止 `git push origin ...`**（会把精简分支推到上游项目）。
- **禁止在 `main` 上随手 `git pull`**（会把 483 个上游提交合进来）。

---

## 2. §4.3 用量脚本（决策 1 = B 时执行）

规格**以 v2 §4.3 为准**（目标、后端 1–11 步、前端 1–9 步、必补测试、验证）。下面是 HEAD `b68ffd42` 的锚点更新和补充。

### 2.1 锚点更新

| 位置 | v2 写的 | 现在 |
|---|---|---|
| `commands/provider.rs` `query_provider_usage_inner` | 570–795 | 570 起；JS 兜底在 **787** 行 `ProviderService::query_usage(...)` |
| `commands/provider.rs` `testUsageScript` | 795–~822 | **795** 起 |
| `commands/provider.rs` 必须保留的测试 | 1184–1290 | `mod native_query_credentials_tests` 在 **1103** 起（zenmux / 火山凭据），保留 |
| `services/provider/mod.rs` 包装 | 5204 / 5214 | `query_usage` **5205**、`test_usage_script` **5215**；`validate_usage_script` 调用 **5376**（保留） |
| `lib.rs` | `mod usage_script` 36；注册 1243 | 36 不变；`commands::testUsageScript` 在 **1201** |
| `Cargo.toml` `rquickjs` | 66、100 | 不变 |
| `provider.rs` `has_usage_script_enabled` | ~120 | **120**；调用方 `tray.rs:331`、`tray.rs:962` |
| `deeplink/provider.rs` 脚本解码 | 268–275 | **269** 起 |
| `UsageScriptModal.tsx` | GENERAL 模板 73、NEW_API 91、`testScript` 680、`webdavSync` 解构 489 | 73 / 91 不变；`usageApi.testScript` 在 **679**；`webdavSync` 解构已在 §4.2 去掉 |
| `ProviderCard.tsx` | 237 | 不变 |
| `DeepLinkImportDialog.tsx` 脚本正文 | 508–535 | 不变（508 起） |

### 2.2 补充说明

- 新增的 `test_newapi_usage` 命令放 `commands/usage.rs`（非红线），NewAPI 查询函数放 `services/balance.rs`（非红线）。红线文件 `commands/provider.rs` 只做三件事：加 `newapi` 分支、兜底改为"已移除"结果、删 `testUsageScript`。
- `has_usage_script_enabled` 的新语义（`enabled && 有效模板不是 custom/general`）必须与前端 `isUsageQueryActive` 一致；为两者各写一个测试，用同一组输入（有/无 templateType、有/无 accessToken）。
- `services/provider/usage.rs` 删完后如果只剩 `validate_usage_script`，文件保留即可，不要挪位置（减少红线 diff）。
- i18n：`usageScript.*` 里有 13 个 key 在 main 上就已经没人用（`usageScript.requestUrl`、`method`、`headers`、`body`、`queryScript` 等，属上游遗留）。本节只删**因本节变得无人引用**的 key，判断方法见第 4.1 节；上游遗留的不归本批管。
- 能力损失写进 CHANGELOG（见第 4.2 节）。

**提交**：`trim(batch-3): 4.3 remove JS usage scripts, native NewAPI balance`

---

## 3. §4.4 端点测速（仅当决策 2 改为"砍"）

范围以 v2 §4.4 为准。锚点更新：`commands/provider.rs` `test_api_endpoints` **833**、自定义端点命令到 **892**（`update_endpoint_last_used` 881 起）；`services/mod.rs` **13**、**26**；`lib.rs` `SpeedtestService` import **61**、注册 **1214–1218**。这几处都是红线，需要按 v2 第 2.2 节表里"待确认"那一行作为受控例外。

**提交**：`trim(batch-3): 4.4 remove endpoint speed test and custom endpoints`

---

## 4. 收尾清理（§4.3 / §4.4 之后，一个提交）

### 4.1 i18n 孤儿 key

实测：以 `main` 为基准，**本批精简新造成的孤儿 key 只有 8 个**（§4.3 完成后会再多一些）：

```
common.error
common.success
common.view
presetSelector.custom
provider.duplicateLiveIdsLoadFailed
providerForm.presets.deepseek
providerForm.presets.openrouter
providerForm.presets.together
```

逐个 `rg -F '"<key>"' src` 和 `rg -F "'<key>'" src` 确认无引用后，四语言同步删。

**不要**去清其余约 270 个"无引用"key：它们在 `main` 上就已存在（上游遗留，如 `proxy.settings.*`、`header.*`、`provider.addOpenCodeProvider`），不属于本批。旧交接文档说的"batch-2 遗留约 45 个退役应用 key"经实测基本不存在——退役应用相关的那几个（`provider.addOpenCodeProvider`、`settings.appVisibility.opencodeDesc`）在 main 上就已经没人用。

判断"本批新造成的孤儿"的方法：用附录 A 的脚本分别对 `main`（`git worktree add` 一个临时目录）和 HEAD 跑一遍，取差集；用完 `git worktree remove`。

### 4.2 CHANGELOG / README

`CHANGELOG.md` 的 `[Unreleased] → Removed` 目前**只有 §4.8 一条**。补齐：
- batch-1：Skills、MCP、Prompts 管理，会话管理器与"从供应商打开终端"，Profiles，模块可见性设置；deeplink 只保留供应商导入。
- batch-2：OpenClaw / Hermes / OpenCode（含 OMO）/ Pi 四个应用退役（老数据保留、不再读写其配置文件；对应 deeplink 返回"已退役"）。
- batch-3：CLI 工具安装/升级器（保留只读环境变量冲突提示）；WebDAV / S3 云同步（改用本地导入导出；老 settings.json 里的同步凭据在下次保存时被丢弃）；Universal Provider（已同步出的子供应商保留为普通供应商）；§4.3 的结果（自定义/通用用量脚本移除、NewAPI 改为内置）；§4.4 若砍也写上。

README 四语言：确认功能列表里不再出现以上功能（§4.2、§4.5、§4.8 的提交已改过一部分，补漏即可）。

**提交**：`trim(batch-3): final cleanup - orphan i18n keys, changelog`

---

## 5. 手工冒烟（必须由人在 `pnpm dev` 下做）

**开始前先备份真实数据**，冒烟会切换供应商、改写 CLI 配置：

```bash
STAMP=$(date +%Y%m%d-%H%M%S)
mkdir -p ~/cc-switch-smoke-backup-$STAMP
cp -a ~/.cc-switch ~/.claude ~/.codex ~/.gemini ~/cc-switch-smoke-backup-$STAMP/ 2>/dev/null
```

（Claude 的 `~/.claude.json`、`~/.claude/config.json` 等若存在也一并备份；做完冒烟按需还原。）

旧数据场景：用上游 v3.20.0 这类老版本生成一份数据目录（含 skills/mcp/prompts/profiles、opencode/openclaw/hermes/pi 供应商、universal 供应商、WebDAV/S3 同步配置、会话日志导入的历史用量），通过设置里的"应用配置目录覆盖"指向它，或临时替换 `~/.cc-switch`。

1. 用旧数据目录启动：不崩、无报错弹窗、供应商列表正常；`~/.config/opencode`、`~/.openclaw` 等退役应用配置文件的修改时间不变。
2. 添加 2 个 Claude 供应商 → 开代理 → 故障转移队列生效 → 让一家失败，观察切到另一家。
3. 配置全局降级阶梯，健康度面板有数据。
4. Codex 官方订阅登录 → 切第三方 → 切回官方，订阅仍可用（`~/.codex/auth.json` 未被污染）。
5. `ccswitch://` 导入一个供应商；再导入一个带 `usageScript` + `usageAccessToken` + `usageUserId` 的中转站链接：不报错，导入后 NewAPI 余额可查（§4.3 之后）。
6. 用量面板有请求记录；旧数据里会话日志导入的历史用量仍显示；DeepSeek 余额、Kimi/GLM coding plan、Copilot、NewAPI 中转站余额都能查；老的自定义脚本配置显示为未启用、不报错；用量面板里不再有"重建 Codex 用量"。
7. 原 universal 同步出的 `universal-claude-*` 供应商仍在列表中，可切换、可进故障转移队列。
8. 本地导出 → 导入一次；老导出文件能导入；备份恢复正常。
9. 在一个导出了 `ANTHROPIC_BASE_URL` 的终端里 `pnpm dev`：出现**一条**只读冲突横幅，来源显示为"系统环境变量"类标签，没有删除按钮，关闭后同一会话内不再出现。

每项记录"通过 / 不通过 + 现象"，不通过的回到对应节修。

---

## 6. 独立 review 与合并

### 6.1 独立 review

- 范围：`main..HEAD`（**不是** `ee0bd743..HEAD`）。
- 逐条核对：红线文件 diff 只含 v2 第 2.2 节受控例外 + `calculator.rs` 那一行属性；`schema.rs` / `migration.rs` 零改动；每个提交删掉的测试都属于被砍功能；没有掏空测试；没有新的 `#[allow(dead_code)]`（测试模块内除外）。
- 由没参与执行的人或一个独立的只读 review 代理来做；只读，发现问题回到执行者修。

### 6.2 合并与发布（决策 4 确认后执行）

分支是叠加的：`trim/batch-1-management-screens` ⊂ `trim/batch-2-retired-apps` ⊂ `trim/batch-3-power-features`。按默认方案：

1. 仓库主人提供自己 fork 的仓库地址，加为 `fork` remote：
   ```bash
   git remote add fork <仓库主人的 fork 地址>
   ```
2. 本地快进合并：
   ```bash
   git checkout main
   git merge --ff-only trim/batch-3-power-features
   ```
3. 把 `main` 改为跟踪 fork，避免误从上游拉取：
   ```bash
   git push -u fork main
   ```
4. 三个 trim 分支按需推到 `fork` 留档，或合并后删除本地分支。
5. **任何一步都不 push 到 `origin`。**

若仓库主人希望走 PR 审阅：在**自己 fork 的 GitHub 仓库**上从 `trim/batch-3-power-features` 向 `main` 开一个 PR，正文按批次列出各提交和受控例外；或者三个分支开叠加 PR。

### 6.3 上游同步（决策 4 的后续，不在本批执行）

精简后与上游差异极大，定期整体合并上游不现实。建议做法：定期看上游的 `fix(proxy)` / `fix(usage)` / `fix(codex)` 等与保留功能相关的提交，逐个 cherry-pick 进来，每次跑全套门禁。例如上游最新的 `5667b287 fix(usage): treat explicit-zero OpenAI cache fields as unreported (#8045)` 就属于值得评估的那类。

---

## 7. Definition of Done（整批）

- [ ] 决策 1、2、4 已由仓库主人确认
- [ ] §4.3 完成（或按决策跳过），§4.4 按决策处理
- [ ] 收尾清理完成：本批新增的孤儿 key 清零，CHANGELOG 覆盖 batch-1/2/3 全部移除项
- [ ] 全部门禁实跑通过，正反 invoke 扫描、i18n 一致性干净
- [ ] 冒烟 1–9 全过并留记录
- [ ] 独立 review 通过（范围 `main..HEAD`）
- [ ] 按决策 4 合并 / 推送，**未向 `origin` 推送任何东西**

---

## 附录 A：孤儿 i18n key 扫描脚本

保存为任意位置的 `i18n_orphans.mjs`，用法：`node i18n_orphans.mjs <仓库根目录> <输出文件>`。
规则：key 的完整字符串以引号形式出现在 `src/**/*.{ts,tsx}` 中即视为有引用；以模板字符串 `` `a.b.${x}` `` 或 `"a.b." + x` 形式出现的前缀视为动态引用。结果是"候选"，删除前仍要人工 `rg` 确认。

```js
import fs from "node:fs";
import path from "node:path";
const root = process.argv[2];
const locale = JSON.parse(fs.readFileSync(path.join(root, "src/i18n/locales/en.json"), "utf8"));
const keys = [];
const walk = (o, p = "") => { for (const k in o) { const v = o[k]; if (v && typeof v === "object") walk(v, p + k + "."); else keys.push(p + k); } };
walk(locale);
let src = "";
const read = (d) => { for (const e of fs.readdirSync(d, { withFileTypes: true })) { const f = path.join(d, e.name); if (e.isDirectory()) { if (!f.includes("i18n/locales")) read(f); } else if (/\.(ts|tsx)$/.test(e.name)) src += fs.readFileSync(f, "utf8") + "\n"; } };
read(path.join(root, "src"));
const dyn = new Set();
for (const m of src.matchAll(/`([a-zA-Z0-9_.]+\.)\$\{/g)) dyn.add(m[1]);
for (const m of src.matchAll(/["']([a-zA-Z0-9_.]+\.)["']\s*\+/g)) dyn.add(m[1]);
const strip = (k) => k.replace(/_(one|other|zero|few|many)$/, "");
const orphans = keys.filter((k) => {
  const b = strip(k);
  if (src.includes(`"${b}"`) || src.includes(`'${b}'`) || src.includes("`" + b + "`")) return false;
  const parts = b.split(".");
  for (let i = parts.length - 1; i > 0; i--) if (dyn.has(parts.slice(0, i).join(".") + ".")) return false;
  return true;
});
fs.writeFileSync(process.argv[3], orphans.join("\n") + "\n");
console.log("total keys", keys.length, "orphan candidates", orphans.length);
```
