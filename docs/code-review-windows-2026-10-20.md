# 增量代码审查与 Windows 安装包：2026-10-20

本轮以 `release/windows-build-manifest-2026-10-19-r3.json` 和其中记录的源码快照为基线，核对清单与快照摘要后逐文件比较。用户新增修改涉及 7 个文件，主要是客户端重启、前端启动动作和 Codex provider 标识；依赖与打包配置未变化。保留原有工作区、模型草稿、备用模型链和恢复语义，没有提交、推送或发布代码。

## 审查与修复

| 优先级 | 发现 | 修复与验证 |
| --- | --- | --- |
| P1 | 按进程名执行 `taskkill /IM /T /F` 或全局 `pkill`，会影响所有同名进程；Windows 的大小写比较还无法区分 Claude Desktop 与 Claude CLI。停止失败被忽略时仍会继续启动。 | CLI 直接打开新项目会话并保留旧会话；Desktop 仅对明确目标请求优雅退出，Windows 按完整可执行路径核对 PID 并使用 CloseMainWindow，不执行全局或强制结束。未知身份、拒绝、查询失败、超时不当作退出成功；提供保存并手动退出指引。Store 用户手动退出后可再次点击打开。mock 策略先记录 4 项失败，修复后回归。 |
| P1 | 旧绑定的 keyless projection 没有固定 Codex provider 标识。解析器直接改为 custom，会使旧 company_workspace 绑定再次解析时发生漂移。旧测试动态调用新解析器，无法覆盖真实旧格式。 | 新绑定显式记录允许的 custom 标识；旧引用缺字段时保持 company_workspace，拒绝未知标识。使用硬编码旧 TOML 验证迁移及逐字节恢复，不改变 Selection 或 journal payload hash，不在 projection 中保存凭据。先记录 2 项失败，再验证修复。 |
| P2 | 启动命令同步执行退出等待；成功启动也没有按绑定代更新持久状态，前端仅刷新会继续显示需要重启。 | 阻塞启动流程移入 spawn_blocking，新流程辅助查询设置时限；仅清理自己的超时辅助进程。成功后核对连接、修订、操作和模型仍一致再记录启动请求。失败不清状态，配置/回答是否生效仍需客户端确认。 |
| P2 | 前端不刷新启动结果、保留旧成功反馈，并允许启动与配置操作并发。CLI 使用“重启”容易误解为旧会话被替换。 | 启动前清反馈，所有已提交结果后刷新后端；启动期间禁止并发配置。CLI 使用“新会话”，Desktop 提示保存工作；保留旧 IPC 默认 restart=false。 |
| P2 | 启动错误后刷新失败时，同步错误被原错误覆盖；启动已提交但同步失败时，提交反馈仍保留。 | 同时显示原错误与状态同步失败原因，清除不完整成功反馈；保持后端状态、不做乐观成功，finally 释放 busy。两个真实 RED 回归后通过。原 refresh 已捕获异常，未复现 unhandled rejection。 |

Windows 进程路径作为环境数据传入固定 PowerShell 脚本，未插入命令字符串。CLI 项目目录与可执行文件采用独立参数/已存在的安全转义路径。测试使用临时文件、mock 和受控 sleep/exit 辅助进程；未停止或启动真实客户端、修改真实客户端配置、使用真实凭据或请求公司模型服务。

## 最终验证

- 前端全量 87 个文件、558 项通过；工作台专项 5 个文件、55 项通过。TypeScript、格式检查通过。
- Rust 全量本轮重跑：13 个测试可执行文件，共 2125 项通过、2 项既有 ignored、0 失败。工作区专项 66 项包含新策略、状态代次和 Codex 兼容回归；没有复用 r3 的旧 Rust 检查结果。
- macOS 严格 Clippy（all-targets、-D warnings）通过；Windows release all-targets 严格 Clippy 同样通过，NSIS 安装包构建成功。
- 合同测试 13 项及 IPC/翻译合同扫描通过；动态翻译人工检查提示保留。AppleScript 仅作语法编译校验，没有执行客户端退出动作。
- 工作台组件覆盖率：语句 90.93%、分支 85.56%、函数 89.65%、行 92.71%。全项目前端覆盖率：语句 55.69%、分支 54.00%、函数 48.92%、行 56.26%，仍未达到仓库 80% 目标；Rust 总体覆盖率未测量。专项覆盖率不代表全仓覆盖率。
- 最终冻结 544 个构建输入；构建结束再次核对源码摘要，并对完整归档逐文件验证。证据目录保存本轮 RED/GREEN、完整最终测试和构建日志、源码快照及相对 r3 的精确 diff。

## 交付与边界

目标安装包为 `release/CC-Switch-3.92.0-Windows-x64-20261020-setup.exe`，版本保持 3.92.0。同目录提供 SHA-256 校验文件、`windows-build-manifest-2026-10-20.json`，证据保存在 `windows-review-evidence-20261020/`。上一轮 r3 安装包在本轮开始时存在，构建期间复查已不在原路径；本轮未删除或重建旧包，旧清单保持原摘要。

使用现有 `bash scripts/build-windows-from-macos.sh`，复用 cargo-xwin、Windows SDK/CRT、LLVM 和 NSIS；不修改全局配置、不关闭签名/TLS/完整性校验。安装包无 Authenticode 签名，未进行 Windows 实机安装或交互验证。PowerShell、AppleEvent、Store 入口和实际客户端退出确认仍需目标系统验收；mock IPC 测试不等于真实 Tauri/WebView E2E。

最新只读依赖审计仍有构建依赖 high 1、moderate 1：braces 3.0.3（GHSA-vfj7-8cjw-p6xm）和 postcss-selector-parser 6.1.3（GHSA-rj75-hqrm-r3gf）。本轮没有升级依赖。旧状态页中的进程/Store 探测仍有同步、无时限的基线实现；本轮新启动/重启流程使用独立有时限的查询。Windows Desktop 实际配置目录和 Store 配置定位仍待实机核实，不将源码检测写成路径已验证。其他未涉及的基线限制见 r2/r3 报告。

## 交付核对

安装包 6290714 字节（6.00 MiB），SHA-256 为 `becdd37de1c95de44250447b7840d48daff0f84d218abf004b89ca4e773705b9`。应用为 AMD64 PE32+ GUI，版本资源 3.92.0；NSIS 引导器为 PE32。交付脚本另外确认两者签名表为空，构建产物时间晚于源码冻结，应用与安装器摘要均不同于 r3，544 项源码摘要和归档内容一致。

构建保留交叉编译实验性、未签名、`__TAURI_BUNDLE_TYPE` 缺失、非 Windows NSIS 字符集和 Vite chunk 体积警告；updater 已禁用，不将更新器兼容性视为验证通过。
