# cc-switch 精简收尾执行方案 V6（交接版）

> 日期：2026-10-12。代码基线：`trim/batch-3-power-features` @ `e1f4fcaa`。
> 本文基于当前仓库和安装状态的只读核查；本轮只编写方案，不修改代码、不安装、不推送。
> V4/V5 已完成项不重做。后续执行者应先阅读本方案，再参考 V5 的冒烟清单。

## 1. 结论与当前状态

功能删减主体已经完成。下一阶段重点是验证可交付性与安装验收；没有证据要求再做一轮大规模删除。

| 项目 | 当前证据 | 后续处理 |
|---|---|---|
| V4 S1–S8 | 已提交 | 不重做 |
| V5 D1、D2、D3-A、D4、D5 | 均已完成，见 V5 执行记录 | 只审查/修复发现的问题 |
| D1 | `57ddab9c` | 已退役 Gemini/Grok 客户端；保留协议及历史数据兼容 |
| D5 | `4b7fd7e1` | AppId 只含 3 个应用，en/zh 各 859 个 key |
| 工作区 | 本方案编写前干净 | 后续不得覆盖别人新增的改动 |
| main | `455e3c57`，落后当前 trim 分支 41 个提交，无独有提交 | 发布通过后本地快进 |
| origin | 仍指向上游，push URL 未禁用 | 发布流程中设置防误推；不向 origin 推送 |
| 已安装应用 | `/Applications/CC Switch.app` 为 3.90.0 | 尚待备份、构建、替换、冒烟 |
| 历史上游应用 | `/Applications/CC Switch 3.16.5.app.bak` 仍存在 | D6，另行确认后处理 |
| 本机数据 | 本轮只读核查 4 个应用 enabled/live_takeover_active 均为 0，proxy_live_backup 为空 | 安装前重查，不能沿用本次快照 |
| 验证 | 上轮 Rust 1931 库测试 + 107 集成测试通过；2 忽略；前端 79 文件/484 用例通过 | 新代码变更后重新执行 |
| 缺口 | 无覆盖率结果、无安装包验证、无真实数据冒烟、历史依赖告警 | 按下列顺序补齐 |

**建议顺序：A 工具链 → B 安全依赖 → C 针对性验证 → D 轻量文档收尾 → E 发布安装 → F 可选进一步清理。**

## 2. 已定边界（执行者必须保留）

1. 只管理 Claude Code、Claude Desktop、Codex；核心为供应商路由、故障转移、熔断和模型降级。
2. 保留认证中心、连通性检查、端点测速、ccswitch:// 供应商导入、本地导入导出及备份。
3. D3 选择的是 **A**：后端费用计算、日志及 4 个成本命令保留；现有 `costMultiplier`/`pricingModelSource` 保存时保留。不擅自改成 B。
4. 保留 Gemini 上游协议转换及 Codex 的 Grok 形态 TOML 解析；`grok_config.rs` 与前端 `grokBuildConfig.ts` 中剩余的解析能力有实际调用。
5. 保留 AppType 的旧枚举、serde/FromStr、历史数据库行及兼容字段。`is_additive_mode()` 仍只包含原来的 4 个应用。
6. 不改 `database/schema.rs`、迁移及 schema 版本；不让上游版本打开此 fork 的数据目录。
7. 保留身份、名称、identifier 和数据目录。版本当前三处均为 3.91.0，无新增发布需求时不机械加版本。
8. V4 红线继续适用，V5 执行记录所列 D1–D5 受控例外有效。额外删除受保护实现需先明确边界，不以“pub 未报警”或“名字像旧功能”作为删除依据。
9. H1 上轮未选择执行；D6 未授权删除。本文列为可选，不代表已批准执行。

## A. 修复可复现构建入口（发布前必做）

**已知问题：**本机 pnpm 自动切换项目指定的 10.12.3 时，出现 registry 拉取/签名验证失败。上轮通过直接调用已安装 CLI 完成门禁，但 `pnpm build` 的正式构建链仍需验证。

执行：
- 检查 `node --version`、`pnpm --version`、packageManager、锁文件、registry/proxy 配置的相互一致性。配置中如有凭据，仅检查是否存在，禁止打印值。
- 区分网络访问失败、缺失版本与真实完整性不一致；从可信来源恢复所声明的包管理器版本。不要关闭签名、TLS 或完整性校验。
- 若确需变更 Node/pnpm 基线，单独提交并同步开发说明和 CI；不要同时重建全部依赖版本。
- 在临时工作副本验证 `pnpm install --frozen-lockfile`，避免在唯一工作副本里先删除 node_modules。

验收：标准 pnpm 命令可用；冻结安装不改锁文件；`pnpm build:renderer` 能产出；正式 Tauri 构建不再卡在 beforeBuildCommand。

## B. 历史依赖安全收尾（发布前审查，分批修复）

上轮审计快照为 3 critical / 21 high / 17 moderate / 4 low，不是本轮新增漏洞，也不是当前实时审计结果。

执行：
1. 重新执行 `pnpm audit --json`，保存脱敏报告，核对直接/传递依赖路径及实际运行环境。补查 Rust 依赖审计；此前没有 Rust 安全审计通过的证据。
2. 优先检查运行时输入解析依赖（例如 smol-toml），以及 critical 的 Vitest/Tinypool 开发工具链。
3. 开发依赖与正式应用依赖分别记录影响：测试 UI/API 服务暴露和不可信测试执行的风险不能等同于正式 Tauri 应用可被远程利用，也不能因此忽略。
4. 以重新查询的官方公告和兼容性为依据选择修复版本；不要只升级 Vitest 就假设 Tinypool 已修复，不盲目跨主版本 override。
5. 每批依赖升级独立提交，复跑其受影响测试及构建。若需要大版本迁移，将配置迁移和行为变化明确列出。

验收：critical/high 逐项有修复证据或有依据的风险处置记录；运行时可利用问题必须修复。未解决项不得把审计标成通过。不要为达到“零告警”批量更换整套框架。

## C. 验证补齐与回归（必做）

### C1 覆盖率与测试基线

- 安装与最终 Vitest 版本匹配的 coverage provider，再运行覆盖率；此前缺少 `@vitest/coverage-v8`。
- 同时报告全仓覆盖率与本次改动关键模块的覆盖率，明确统计范围。若未达项目 80% 要求，优先覆盖真实风险；不能通过大面积排除文件或删除难测代码达标。
- 对 Rust 若没有覆盖率工具，明确标注未测；不要用测试数量冒充覆盖率。
- 核实被忽略测试的原因与平台关系；未执行项记录原因，不为凑数字启用性能诊断或 WSL 专用测试。

### C2 重点补强（优先于泛化测试）

现有公共 `recover_from_crash()` 测试已覆盖退役备份保留、恢复失败备份保留和成功恢复清理。建议补：

| 场景 | 预期 |
|---|---|
| `stop_with_restore` / `stop_with_restore_keep_state` | Claude/Codex 成功恢复才清对应备份；Gemini/Grok 原备份及目录原样保留 |
| 启动接管中途失败 | 回滚不丢退役备份或失败应用备份，不把代理占位符保存成真实凭据 |
| 已有/首次创建的旧 config.json | 旧字段可读取；自动导入不访问 Gemini/Grok；已存供应商不被清空 |
| Grok 形态 Codex TOML | 模型、地址、凭据提取仍正确；声明环境变量未设置时不得偷用 XAI_API_KEY |
| Claude 的 Gemini 上游格式 | 协议转换、流式响应和降级链仍可用 |
| 旧用量/计费 meta | usage_script 忽略；现有计费参数在编辑供应商后仍保留 |
| 深链接 | Claude/Codex 正常；Gemini/Grok 在解析、预览和导入入口均明确退役；不能解析环境变量凭据 |

不得为满足已退役行为而恢复旧实现，也不得删除 Claude/Codex 混合测试中的有效断言。

### C3 最终门禁

```bash
pnpm install --frozen-lockfile
pnpm typecheck
pnpm vitest run
pnpm format:check
pnpm build:renderer
cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings
cargo test --manifest-path src-tauri/Cargo.toml --all-targets
```

另做：改动 Rust 文件的 rustfmt 检查、覆盖率报告、正反 invoke 扫描、i18n 键/占位符一致性、动态翻译键检查、死文件候选人工核实、红线 diff 审查。

- invoke 扫描必须支持跨行及泛型，避免把 `get_init_error` 误删；反向剩余 4 个成本命令是 D3-A 的允许项。
- 代理测试需要 localhost 临时端口，沙箱禁止监听时用获准的测试环境；不要把权限失败当成代码回归，也不要因此跳过测试。
- 测试使用隔离 HOME/测试数据，不指向真实 `~/.cc-switch`。真实客户端操作只在 E 阶段完成备份后进行。
- 每节提交写清删除/替换的测试、受控例外、实际命令及数字；提交前独立复核 staged diff。

## D. 少量文档/描述收尾（建议执行）

- `package.json.description` 仍写 Gemini CLI；改为当前 3 个受管应用的描述。
- README/CHANGELOG 的当前版本摘要补上 D1“客户端后端正式退役”和 D5；保留历史发布记录，不全文抹掉 Gemini/Grok 名称。
- V5 开头的旧基线、测试数字和“仅表层退役”等是历史快照；将本方案/最终执行记录作为当前状态入口，不继续照旧 HEAD 执行。
- 可在现有 `scripts/` 增加一个可复用的只读门禁脚本，明确允许项、支持跨行 invoke，避免下次靠临时脚本手工判断。不要引入大型检查框架。

验收：开发说明、安装版本、支持范围和验证入口一致。

## E. 发布、备份、安装与真实冒烟（真正完成交付的必做部分）

### E1 锁定发布提交

先完成 A–D，工作区干净，记录通过门禁的 commit。只做本地 `main` 快进合并，禁止向 origin 推送或在 main 上拉取上游。

按 V5 R2 设置防误操作：取消 main 的上游跟踪，禁用 origin 的 push URL；如日后要云端备份，再单独配置私有远端。

### E2 安装前检查与完整备份

1. 退出 CC Switch，确认不再有写数据库或配置的进程；涉及 Desktop 配置时也退出对应客户端。重查 enabled/live_takeover_active 及 `proxy_live_backup`，与当前快照无关。
2. 若发现退役应用仍被旧版接管或有历史备份：暂停替换，先备份现场，明确恢复路径；新版不会替退役客户端恢复文件，不能直接删备份。
3. 备份清单：
   - `~/.cc-switch`、`~/.claude`、`~/.codex`、`~/.claude.json`。
   - 设置中实际配置的目录 override；只备份默认目录可能漏掉有效配置。
   - **V5 遗漏项：**`~/Library/Application Support/Claude/claude_desktop_config.json`、`~/Library/Application Support/Claude-3p/claude_desktop_config.json` 及 `Claude-3p/configLibrary/`。
   - `/Applications/CC Switch.app`。
   - 如存在 Gemini/Grok 历史接管现场，另保留对应文件与数据库备份，不纳入自动清理。
4. 备份目录限制访问权限；备份包含账号凭据，不提交 Git。
5. 数据库使用 SQLite 一致性备份，或在完全停止写入后复制完整数据库及 WAL/SHM；不能只凭数据库主文件大小相同判定成功。对备份执行 `PRAGMA quick_check` 并确认关键表可读。
6. 记录备份绝对路径、文件清单和缺失项。不要用 `2>/dev/null` 把真实复制失败一起吞掉。

### E3 正式构建与体积实测

- 在已验证提交构建 `pnpm build`；若只有 DMG 的 Finder/AppleScript 环节失败，可使用 `pnpm tauri build --bundles app`，清楚记录仅交付 app。
- 校验 Info.plist 版本、identifier、签名检查及可执行文件；仅前端 Vite build 不算桌面包构建通过。
- 补测精简收益：在相同架构、release 参数和工具链下比较已安装旧包与新包的可执行文件大小、app 总大小；记录启动时间/空闲内存时控制同一配置与场景。
- 删除行数、debug target 大小、压缩包大小不能替代运行体积及资源收益；没有测量就不承诺节省比例。

### E4 替换与冒烟

替换 `/Applications/CC Switch.app` 前取得明确安装授权，确认旧版已退出、备份有效、新包已验证。优先保留旧包并替换，不先无条件删掉唯一可用安装。

执行 V5 R6 的 12 项，并增加：
- 退役客户端 HTTP 入口不可用；启动、退出及恢复过程中旧客户端文件内容不变。
- D1 历史备份保留场景先在隔离数据中验证，不能人为损坏真实数据来测试。
- 供应商编辑后旧计费 meta 保留；用量入口仍不存在。
- 三个受管应用可见性、托盘切换、登录切换、故障转移及模型降级。
- 端点测速、连通性、深链接普通/旧 usage 参数导入、本地导入导出、日志继续记录。

冒烟前记录当前真实供应商数量、日志行数、可见性设置等；V5 的 4568 行与供应商数量是旧快照，不作为新的固定阈值。日志应比本次基线增长。

用临时供应商完成测试，结束删除测试数据并恢复用户可见性/代理状态。存在真实请求费用或账号交互时由仓库主人协同。

### E5 完成记录与回滚

记录发布 commit、构建命令/架构、包版本、备份位置、12+ 项冒烟结果、异常及未测项。严重失败则停止新版，保留失败现场，恢复本 fork 3.90.0 及必要的一致性数据备份；不得用上游 3.16.5 恢复本 fork 数据。

## F. 可选进一步精简（另行选择，不阻断上述交付）

1. **H1 仓库卫生**：上游发布脚本、社区模板、flatpak、社区文档。上轮未选择执行；通常改善仓库整洁度，不等于明显缩小安装包。保留 LICENSE、构建引用的 wix 和有用 CI。
2. **D6 上游旧 app**：冒烟通过后再决定删除 `/Applications/CC Switch 3.16.5.app.bak`；不要与本 fork 的可回滚备份混淆。
3. **第二轮死代码审查**：`ProxyService::{get_config,update_config,is_takeover_active}`、DAO `delete_all_live_backups`、`RequestContext::with_model_from_uri`、Copilot `fetch_usage`/`fetch_usage_for_account` 等仅作候选（认证与 token 获取本身继续保留）。逐项检索生产/测试/导出调用，评估收益；受保护文件需列明新增例外后再删。不要通过删除高价值测试来证明代码“无人使用”。
4. **构建缓存空间回收**：`src-tauri/target` 是缓存，不是应用体积。只在新包和回滚产物已保全后按需清理；预告后续全量重编译成本。
5. **其余老应用后端/兼容结构**：如要进一步删除 OpenCode/OpenClaw/Hermes/Pi 历史数据结构或 schema 列，视为新的迁移项目，不纳入此次收尾。

## 3. 建议分批提交与验收单

提交顺序：工具链恢复（若需改配置）→ 开发工具依赖修复 → 运行依赖修复 → 恢复/兼容回归 → 文档描述 → 本地发布记录。各批独立审查，不将依赖大版本升级与路由逻辑改动塞进一个提交。

- [ ] A 标准 pnpm 冻结安装与构建链恢复
- [ ] B 新审计报告与逐项风险处置，未解决项明确记录
- [ ] C 完整门禁通过，覆盖率有实际数字，缺口有说明
- [ ] D 描述与当前受管范围一致
- [ ] E 发布 commit 已锁定，本地 main 快进且防误推设置完成
- [ ] E 一致性备份可读，包含 Desktop 与 override 路径
- [ ] E 正式 app 构建、版本/签名验证及体积对比完成
- [ ] E 安装获准，真实冒烟通过且测试数据已清理
- [ ] E 发布/回滚记录完成
- [ ] F 只执行仓库主人另行选定的项目

执行者最终交付：提交列表、改动摘要、门禁报告、审计处置、覆盖率边界、构建/安装证据、冒烟结果和可执行的回滚说明。
