# 代码变更审查与 Windows 新构建（2026-10-16）

以 `release/windows-build-manifest-2026-10-14.json` 的源码摘要为上次交付基线，核实当前工作区变化。新增内容集中在公司工作台模型降级、当前供应商解析，以及 Windows 独立版/Store 版 Codex、ChatGPT 识别。保留已有未提交修改，未提交或推送代码；未读取真实密钥、启动真实客户端或使用真实模型服务。

## 已发现并处理的问题

| 优先级 | 可复现问题 | 本轮处理 |
| --- | --- | --- |
| P1 | Windows Store 查询调用 `.creation_flags()` 却没有导入 Windows `CommandExt`，macOS 测试通过但 Windows 目标编译失败。 | 补齐局部 trait 导入及平台条件编译，消除 Windows 未使用变量。初轮 Windows release check 的 E0599 输出已保留。 |
| P1 | 工作台供应商的 `model_fallback_enabled` 固定为 false；原生 Claude/Codex 协议没有接管代理，Desktop 的能力判断也拒绝模型降级。界面启用后实际不会进入降级流程。 | 绑定投影携带不可变策略；resolver 与请求上下文读取同一代策略。有效策略强制经本地代理；Desktop 网关增加独立能力判断，不改变 CLI 接管能力语义。Claude 首装没有配置文件时安全初始化，并保留“文件原先不存在”的恢复快照。 |
| P1 | 策略在验证模型之前就写入，失败、取消或部分成功可改变其他仍在运行的绑定；恢复也未使用保存的旧策略。 | 仅每个客户端成功提交时更新其工作台策略，旧投影保持自己的策略；失败不污染已生效策略，恢复同步还原旧策略。显式 null 表示禁用，不继承高级页阶梯。 |
| P1 | 新的 Selection 可选字段即使为空也参与序列化，改变旧 journal 的 payload hash，使旧操作无法按原请求幂等重放。 | None 字段不参与序列化；回归使用旧格式 journal 验证重放，改变策略仍被判为 payload 冲突。 |
| P1 | Rust 可以省略空 `fallbackModels` 数组；这是合法的多链策略，但前端直接 `.join()` 导致工作台崩溃。 | 收紧真实 API 类型并归一化缺失数组，保留有效空主链，验证读取、回传和编辑均不丢失数据。 |
| P2 | 策略/客户端选择变更不清旧验证结果，运行中仍能增删降级链；连接编辑后，旧验证响应还能落到新配置。 | 失效依赖覆盖策略与客户端选择；运行中禁用全部链操作；使用请求代数及连接/revision/选择快照丢弃旧结果和旧错误。 |
| P2 | 验证入口不检查降级策略，空备用链可显示“验证通过”，到激活阶段才被拒绝。 | `check_selections` 共用策略校验，在连接查询和网络请求前拒绝无效策略。 |
| P2 | Store 识别仅凭 ChatGPT/Codex 显示名、宽泛包名前缀或含 Claude 的字符串，可能错误选择其他程序。 | 只接受目标机器已核实的 `OpenAI.Codex_2p2nqsd0c76g0!App`；拒绝相同显示名及伪装前缀，查询失败不使用输出。未经核实的 Claude Store 包不猜测支持，常规 exe 检测保留。 |

主要实现位于 `src-tauri/src/services/workspace.rs`、`src-tauri/src/services/workspace_platform.rs`、`src-tauri/src/proxy/handler_context.rs`、`src-tauri/src/proxy/model_fallback.rs`、`src/components/workspace/BusinessWorkspace.tsx` 与 `src/lib/api/workspace.ts`。新增独立回归为 `workspace_fallback_tests.rs`、`WorkspaceFallbackReliability.test.tsx`；现有测试断言保留。

当前供应商解析统一使用 `get_effective_current_provider`：仅数据库 current 指向有效工作台投影时优先采用它；普通高级供应商仍保持原有规则。已有真实 Router 回归覆盖高级页旧指针与数据库工作台 current 同时存在的情形。

## 验证证据与边界

- 全量前端：85 个文件、536 项测试通过。TypeScript 与 Prettier 检查通过。
- 前端本轮新增 7 项回归；工作台专项 34 项通过。先记录旧验证/链编辑问题的 5 项行为失败，再记录空数组 `.join` 崩溃，修复后通过。专项覆盖率：语句 88.09%、分支 81.70%、函数 84.31%、行 89.67%。
- 全项目前端覆盖率仍未达 80%：语句 55.12%、分支 53.52%、函数 47.81%、行 55.69%。未缩小统计范围隐藏缺口；Rust 未统计覆盖率。
- 后端新增 7 项真实回归通过；保留旧 journal、无效策略、失败不污染、恢复和代理降级的行为级 RED/GREEN 证据。原生 Claude 没有配置文件的首装路径也先复现失败再修复。
- 三个客户端的真实 loopback HTTP 测试均确认：激活后主模型失败，代理请求备用模型，响应内容为 `OK:backup`，当前 provider 不变。这证明本地代理链路，不代表真实公司网关或客户端已验收。
- 全量 Rust：13 个测试程序，2101 项通过，2 项原有可选性能诊断 ignored。macOS all-targets Clippy（`-D warnings`）、Rust 格式检查及 diff 检查通过。
- 合同测试 13 项通过；扫描通过：189 文件、141 handlers、137 invokes、853 locale keys。动态翻译提示仍保留人工核验边界。
- Windows release all-targets Clippy（`-D warnings`）通过，NSIS 安装包构建成功。应用/安装器 PE 格式、签名表、文件大小、SHA-256、构建输入摘要记录在同日期 release manifest 和证据日志中。
- 证据目录同时保留初轮失败及修复中的输出；最终全量验证以文件名含 `verified` 的日志、Windows `clippy` / `build` 日志为准。

## 尚待处理的事项

1. **P2，Windows 探测没有进程超时。** PowerShell `Get-StartApps` 和 `tasklist` 使用同步 `.output()`，系统查询挂起时会占用状态/激活处理线程。建议统一增加超时并隔离到 blocking 任务。本轮未扩展进程执行框架。
2. **P2，默认工作台未监听降级 toast。** `model-fallback-applied` 的既有监听位于传统界面，默认工作台没有同样的提示。代理仍执行降级并保留后端事件，但界面反馈不完整。
3. 上次报告的并发外部编辑指纹窗口和 Linux 自定义窗口按钮问题未纳入本轮修改，详见 `code-review-windows-2026-10-14.md`。Windows 保留系统窗口装饰。
4. `pnpm audit` 仍有构建依赖 high 1 / moderate 1：`tailwindcss > chokidar > braces@3.0.3`、`tailwindcss > postcss-selector-parser@6.1.3`。本轮依赖文件未变化，未强行跨主版本升级或关闭校验。具体漏洞信息保留在 release 证据 JSON。

## 新安装包

产物：`release/CC-Switch-3.92.0-Windows-x64-20261016-setup.exe`；同名 `.exe.sha256` 可校验，旧的 2026-10-14 安装包保留。产品版本沿用 3.92.0，文件名日期区分构建。

构建命令：

```bash
bash scripts/build-windows-from-macos.sh
```

使用本机现有 cargo-xwin、Windows SDK/CRT 缓存、LLVM 和 NSIS 交叉构建，不更改全局配置，不关闭 pnpm 签名、包完整性或 TLS 校验。此前文档关于“本机没有 SDK、必须 Windows runner 构建”的结论已被实际交叉编译和构建证据取代。

已确认应用主体为 AMD64 PE32+ GUI，NSIS 引导器为 PE32，这不改变包内应用的 x64 架构。未提供 Authenticode 签名；未进行真实 Windows 安装、Store 启动、交互控制台或真实公司模型任务验证。没有把 macOS 单元测试、fixture 或交叉编译等同 Windows 实机验收。

构建日志中的 updater bundle-type 补丁警告、NSIS 非 Windows 控制台字符集提示，以及 Vite 大 chunk 提示保留；updater 已关闭。未宣称所有构建输出没有警告。
