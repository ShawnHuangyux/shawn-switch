# V6 执行与交付记录

执行日期：2026-10-12 至 2026-10-13。输入基线 `e1f4fcaa`；执行依据 [V6 交接方案](trim-plan-v6-handoff.md)。V4/V5 已完成的删除没有重做，F 中未选定的额外删除没有执行。

## 改动与边界

本轮代码/配置提交：`8bcfa0a1` 前端依赖与 TOML 回归；`46cf2203` Rust 安全锁更新；`1267e0ab` 恢复合同与门禁；`b7d53d7e` 工具链/文档/CI；`e85dcb22` macOS 完整资源 ad-hoc 签名；`255ff43e` 交付前新增 QUIC 公告修复。最终正式构建提交为 **`255ff43ef8f3eb920bbf48feeceac9296217de42`**。后续提交仅记录交付结果。

- pnpm 标准入口在获准的网络环境中恢复为项目声明的 10.12.3，临时副本冻结安装通过且不修改锁；没有禁用签名、TLS 或完整性校验。实际 Node 25.4.0，Rust 1.95.0，架构 aarch64；CI 改为读取既有 `.node-version` 的 22.12.0。
- 前端工具升级 Vitest/coverage-v8 4.1.11、Vite 7.3.7、PostCSS 8.5.29；Vitest 4 移除旧 Tinypool。Node/ES2022 类型显式声明，编译 target 仍为 ES2020，spy 类型迁移没有弱化断言。Node 原生脚本测试独立执行。
- 运行时 TOML 解析升级 smol-toml 1.9.1；补充四个大型注释、平面键和损坏 TOML 回归。兼容解析模块全项覆盖率 100%。传递依赖修复均限制在当前 major 和已知受影响范围，无跨 major override。
- Rust 锁定更新 TLS/HTTP 相关依赖及其兼容传递依赖，不改变版本、release profile、业务逻辑或数据库。
- 两种停止代理 API 各新增成功/失败恢复测试。Claude/Codex 成功恢复才清备份；失败 Codex 和退役 Gemini/Grok 备份保留，退役目录字节及条目不变，启用状态符合重启/手动停止合同。
- `services/proxy.rs` 只增加 `cfg(test)` 测试。生产 `proxy/**`、schema、migration、DAO、codex_config 和认证逻辑未改。所有旧测试保留。
- 新增 `scripts/check-trim-contract.mjs`，检查跨行/泛型 invoke、命令注册和 en/zh 键及占位符；反向仅允许四个成本命令。Rust 字符串伪注册、TS 二次别名均有红绿回归测试。
- 首个标准 `pnpm build` 成功产出 app/DMG，但严格 codesign 发现只有 linker 签名、资源未封装。根据 [Tauri 官方 ad-hoc 签名说明](https://v2.tauri.app/distribute/sign/macos/#ad-hoc-signing)，添加 `bundle.macOS.signingIdentity: "-"` 并重新标准构建；新 app 与 DMG 内 app 均通过严格验证，没有 Apple 账号/证书操作或公证。
- README、CHANGELOG 和 npm/Cargo 描述同步三客户端及 D1/D5 状态。旧记录保留。版本三处仍为 3.91.0，identifier 仍为 `com.ccswitch.desktop`。

## 实测门禁

原始报告位于本地忽略目录 `docs/trim-baseline/v6/`，不含账户凭据。

| 项目 | 结果 |
|---|---|
| 临时副本 pnpm install --frozen-lockfile | 通过；锁未变化 |
| 最终工作副本冻结安装 | 通过；锁未变化 |
| pnpm typecheck | 通过 |
| pnpm vitest run --coverage | 79 文件 / 488 用例通过 |
| pnpm format:check | 通过 |
| pnpm build:renderer | 通过；存在既有单个 JS chunk 体积提示 |
| Node 门禁测试 | 13/13，通过；行 91.22%、分支 95%、函数 100% |
| invoke / i18n 门禁 | 188 文件、131 注册命令、127 invoke、859 en/zh 键；四成本命令允许项 |
| 动态翻译 | 13 处已追溯 producer，应用名、健康状态、通知、深链接风险、降级七错误、日志五等级均有翻译；预设当前无 nameKey 赋值，保留原名称 fallback |
| Rust 新恢复测试 | 4/4；既有 crash 恢复基线 2/2 |
| Rust 最终依赖门禁 | all-targets clippy -D warnings 通过；cargo test 1935 库 + 107 集成通过，2 ignored |
| 正式 pnpm build | release/app/DMG 均成功；最终标准构建 release 阶段 3m 06s |
| 应用与 DMG 内 codesign --verify --deep --strict | 两份均通过，完整资源封装，ad-hoc |
| hdiutil verify / 只读挂载 | 通过；Applications 链接正确，包内所有 app 文件 SHA256 与构建目录一致 |
| 隔离原生启动与正常退出 | 通过；三个客户端页签、五设置页签、两语言、v3.91.0 均实机观察 |
| 改动 Rust 文件 rustfmt | 通过 |
| 独立代码与安全审查 | 无阻断代码问题；两项门禁 P2 已修复 |

全前端统计所有 `src/**/*.ts/tsx`，仅排除测试及 `.d.ts`：语句 **53.10%**、分支 **51.96%**、函数 **45.57%**、行 **53.66%**。**没有达到项目全仓 80% 目标**，没有通过扩大排除项达标。关键模块 grokBuildConfig 四项 100%；modelFallbackHelpers 行 95.23% / 分支 87.5%；deepLinkConfigPreview 行 84% / 分支 75%；providerConfigUtils 行 74.47% / 分支 62.13%。Rust 覆盖率未测，测试数量不代表覆盖率。

Rust 被忽略的两个测试是 SQLite backup perf harness / perf diagnostic。WSL UNC 用例在 Windows 条件编译，macOS 不运行。

## 安全审计与残余处置

2026-10-13 交付前重新在线查询，npm 实时审计从 3 critical / 21 high / 17 moderate / 4 low 降到 **0 critical / 1 high / 1 moderate / 0 low**；生产依赖审计 **零漏洞**。全依赖审计仍未通过，剩余项：

| 路径 | 处置与限制 |
|---|---|
| tailwindcss → chokidar → braces 3.0.3，high | [上游议题](https://github.com/micromatch/braces/issues/70)无已发布 patched 版本。只在可信仓库固定 glob 的构建/监听使用，不进入打包应用；不接收不可信 glob。未用跨框架升级掩盖告警。 |
| tailwindcss → postcss-selector-parser 6.1.3，moderate | [官方修复](https://github.com/postcss/postcss-selector-parser/security/advisories/GHSA-rj75-hqrm-r3gf)为 7.1.6；未跨 major 强制 override。仅可信源码 CSS 构建输入。 |

关键官方依据：[Vitest critical](https://github.com/vitest-dev/vitest/security/advisories/GHSA-5xrq-8626-4rwp)、[Vitest mocker](https://github.com/vitest-dev/vitest/security/advisories/GHSA-82fw-gwwq-j7x9)、[迁移指南](https://vitest.dev/guide/migration/)、[Tinypool worker](https://github.com/tinylibs/tinypool/security/advisories/GHSA-5gmw-xhrv-c9v3)、[Tinypool run](https://github.com/tinylibs/tinypool/security/advisories/GHSA-85c8-ppgw-ccpr)、[smol-toml malformed](https://github.com/squirrelchat/smol-toml/security/advisories/GHSA-7w5x-hrqm-74c2)、[smol-toml quadratic](https://github.com/squirrelchat/smol-toml/security/advisories/GHSA-r4xh-jqrq-34v2)。

Rust 使用 RustSec 官方 cargo-audit 0.22.2；2026-10-13 交付前再次下载官方最新公告库，发现额外五项 QUIC 告警并以 0.11.18 修复，刷新后从 8→3；扫描锁文件全部平台，`--no-fetch --no-yanked`。**未检查 yanked 版本**。已知漏洞从 **15→3**；TLS/HTTP 更新为 rustls 0.23.45、webpki 0.103.14、aws-lc-rs 1.18.1/sys 0.45.0、h2 0.4.16、quinn-proto 0.11.18，另修复兼容 anyhow/event-listener/rand。

| Rust 剩余项 | 使用边界与处置 |
|---|---|
| quick-xml 0.38.4，RUSTSEC-2026-0194 / 0195 | [属性检查公告](https://rustsec.org/advisories/RUSTSEC-2026-0194.html)、[NsReader 公告](https://rustsec.org/advisories/RUSTSEC-2026-0195.html)。实际 plist 使用普通 Reader，不调用受影响的 NsReader 或属性迭代 API。修复需提升 plist 并改变 1.85 MSRV 基线，当前不盲目迁移。 |
| rkyv 0.7.46，RUSTSEC-2026-0235 | [官方公告](https://rustsec.org/advisories/RUSTSEC-2026-0235.html)。rust_decimal 可选依赖，默认 serde/std 没有启用 rkyv，不在当前 macOS 编译路径；实际 target aarch64-apple-darwin 的 `cargo tree -i rkyv` 为 nothing to print。 |

交付前新增的 RUSTSEC-2026-0338/0339/0340/0341/0342 均已在 quinn-proto 0.11.18 关闭（[官方 0.11.18 修复公告](https://rustsec.org/advisories/RUSTSEC-2026-0338.html)、[内存防护公告](https://rustsec.org/advisories/RUSTSEC-2026-0341.html)）。上游传递依赖解析带来 rand 0.10/getrandom 0.4/chacha20；没有强制 override。更新前后 macOS `cargo tree -i quinn-proto` 都为 nothing to print。重新标准打包后，app 全部文件 SHA256 与此前已实际启动验收的签名版本完全一致，最终 DMG 内 app 再次逐文件核实一致。

仍有 7 unmaintained、3 unsound 警告：Linux glib、构建工具 rand 0.7、测试依赖 serial_test→scc。保留维护债，不宣称全量 Rust 审计通过。官方修复依据：[rustls](https://github.com/rustls/rustls/security/advisories/GHSA-2mjx-qc3c-rqvc)、[h2](https://github.com/hyperium/hyper/security/advisories/GHSA-q83h-524g-xf6h)、[AWS-LC](https://aws.amazon.com/security/security-bulletins/2026-010-AWS/)、[webpki](https://rustsec.org/advisories/RUSTSEC-2026-0104.html)。

## 发布与备份

本轮只交付可安装 DMG，尚未取得替换 `/Applications/CC Switch.app` 的明确安装授权；没有替换旧版，也没有发起真实付费请求或账号登录切换。F 中 H1、D6、额外受保护死代码删除及构建缓存清理均未执行。

安装前本轮重新只读核实：CC Switch 没有运行进程；四应用 enabled/live_takeover_active 都为 0；proxy_live_backup 为空；schema 19；数据库 quick_check 为 ok；providers 8 行（Claude 2、Desktop 1、Codex 3、历史 Gemini 1、Hermes 1）；请求日志 4568。该数字只是本轮备份时基线，后续安装应重查。

完整私有备份：`/Users/huangshawn/Downloads/代码/cc-switch-project/cc-switch/release/private-backup-v6-20261012-complete/`（根目录 0700，不提交 Git），包含 `.cc-switch`、`.claude`、`.codex`、`.claude.json`、两份 Desktop JSON 和 Tauri 路径设置。所有目录 override 均为空。缺失项已记录：Claude-3p/configLibrary、.gemini、.grok。运行时两个 socket 明确跳过；Codex 自身正在使用，日志为复制时快照。SQLite 使用一致性 backup API，quick_check=ok，关键表可读；没有只复制主库。完整清单见备份目录 `manifest.json`。

旧安装 app 备份：`/Users/huangshawn/Downloads/代码/cc-switch-project/cc-switch/release/rollback-3.90.0/CC Switch.app`。安装前旧版本为 3.90.0、arm64；二进制 29,406,304 bytes，app 文件合计 30,452,375 bytes。原始工具链无法追溯，因此后续差值仅为安装体积实测，不是控制相同工具链的性能结论；没有承诺启动/内存收益。

正式产物：`release/CC-Switch-3.91.0-macOS-arm64-V6.dmg`，**10,627,298 bytes（10.63 MB / 10.14 MiB）**，适用 Apple Silicon / macOS 12.0+。版本 3.91.0，identifier `com.ccswitch.desktop`。相邻 `.sha256` 文件包含校验值：

```text
c8d88086e9cf2978f75502b5d8f2a466838adfd675bd69103681a5b3d977242f
```

app 文件总量 **21,032,287 bytes（21.03 MB）**，可执行文件 **19,983,776 bytes（19.98 MB）**。与旧安装比为少 9,420,088 bytes 的 app 文件总量；旧包工具链不可追溯，不将这个差值称为严格控制条件下的性能收益。启动耗时/空闲内存没有测量。

正式构建 `pnpm build` 经过 beforeBuildCommand，renderer 和 Rust release 都成功；macOS 包资源签名严格通过，DMG CRC 校验通过。只读挂载后核对 Info.plist、arm64 可执行文件及 Applications 链接，再逐文件 SHA256 确认包内 app 与构建目录完全一致。最终 QUIC 修复提交下通过 all-targets clippy 与 1935+107 Rust 测试；签名修复提交下重新跑过 79/488 前端测试、all-targets clippy 和 1935+107 Rust 测试，仍为全通过；仅两性能诊断忽略。

原生 DMG 应用以 `CC_SWITCH_TEST_HOME=/tmp/cc-switch-v6-smoke` 运行。启动使用独立 schema 19 数据库，Claude/Claude Desktop/Codex 各一官方测试环境种子；数据库 quick_check=ok。实机 AX 和截图验证三个客户端入口、各页签正常导航、五个设置页签、仅简中/英文及关于页 v3.91.0；正常关闭时进程退出码 0。退役 Gemini/Grok 哨兵文件的 SHA256 在启动/退出后不变。真实数据库、settings、Claude/Codex auth/config、Desktop JSON 和路径配置等九个列入校验的路径，其 SHA256 或缺失状态在测试前后相同。临时挂载已卸载；没有发起真实付费请求、OAuth 登录或系统安装。

本地 main 已从 455e3c57 快进到正式构建提交，取消 origin 跟踪，origin.pushurl=DISABLED，没有 fetch/pull/push。后续结果记录提交同样仅本地快进。

安装方式：双击 DMG，将 CC Switch.app 拖到 Applications。包采用 ad-hoc 签名，**没有 Apple 公证**；如系统拦截首次打开，可按 [Tauri 官方说明](https://v2.tauri.app/distribute/sign/macos/#ad-hoc-signing)在「系统设置 → 隐私与安全性」允许。覆盖旧安装前应先退出旧版和相应客户端，重查接管状态并确保上面的备份仍适用于当前数据。

真实数据的 V5 R6 路由、订阅切换、故障转移、付费模型降级、连通/测速、导入导出、深链接及日志增长仍需安装授权和账号协同，未执行项没有标成通过。对应合同由隔离自动化回归覆盖，不能等同于真实账户验收。

回滚：停止新版后，用已保全的本 fork 3.90.0 app 替换；必要时在所有相关客户端停止后恢复一致性数据备份。不要运行上游 3.16.5 打开本 fork 数据。交付包本身尚未安装，当前系统没有需要回滚的安装变化。

## 交付边界

代码收尾、正式 DMG、严格签名/完整性校验及隔离启动交付完成。全仓 80% 覆盖率、两项 npm 和三项 Rust 审计告警尚未关闭，处置范围见上文；真实安装/账号冒烟未执行。因此不能把 V6 全部验收格或全量安全审计标成通过。
