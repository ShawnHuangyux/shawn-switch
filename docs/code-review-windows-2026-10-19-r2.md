# 增量代码审查与 Windows 安装包：2026-10-19 r2

基线为同日上一轮 `release/windows-build-manifest-2026-10-19.json`。开始审查时有 6 个记录内文件变化：`claude_desktop_config.rs`、`services/workspace.rs`、`workspace_activation_tests.rs`、`App.tsx`、`BusinessWorkspace.tsx`、`BusinessWorkspace.test.tsx`，没有新增文件。依赖清单和锁文件未变。

保留用户本次设计：公司工作台为唯一界面入口；移除高级设置入口；Desktop 切换模型时保留 MCP、权限和出站限制；旧供应商接管可以迁移到工作台。未提交、推送或发布代码，未启动真实客户端或使用真实凭据/模型服务。

## 发现与修复

| 优先级 | 问题 | 修复与证据 |
| --- | --- | --- |
| P1 | 旧 CLI 已被真实代理接管时，激活先释放接管，文件因此改变；随后指纹检查却仍按原代理快照判断，导致迁移失败，并可能留下旧代理已停的恢复状态。原来只设置 `enabled=true` 的测试不能代表真实接管。 | 保留旧接管直至严格指纹核验后，通过已有 hot switch 完成目标备份/current 迁移；Claude 直连需要释放接管时，释放的是新供应商那一代。真实 loopback 回归覆盖 Claude 直连、Claude 代理、Codex 代理的成功与最终验证失败补偿，检查配置字节、原始备份、双 current、enabled 和服务状态。已记录 RED → GREEN。 |
| P1 | 新迁移成功路径重建 Claude 配置时，会丢掉原来的 permissions、hooks 等非路由根设置。 | 从本次原快照补入缺失的非路由根字段，同步到 live 及代理的 direct backup。旧 env、model、apiKeyHelper、登录/AWS 认证辅助字段不覆盖新路由；provider 表继续只存引用。配置保留断言先失败再通过。 |
| P1 | Desktop 新合并逻辑仍调用会把数组/null 转成空对象的旧读取助手，后面的“不是对象则报错”无法生效；非法已有 profile 会被当成新配置覆盖。 | 新增专用严格读取，只将 NotFound 视为新文件；其他读取、JSON、类型错误在 token 创建和配置写入之前拒绝。保持四份文件原字节。未改变旧助手其他调用点的兼容语义。 |
| P2 | Windows 相邻旧路径选择逻辑会按 `Claude*` 前缀选中 `ClaudeCode`、`Claude-backup` 或 `Claude-3p-backup`，可能向错误目录写配置。 | 仅保留项目原有 `LOCALAPPDATA/Claude` 与 `Claude-3p` 约定，移除前缀猜测。首装使用相同约定，目录被文件占用则报错。纯路径/文件 fixture 在 macOS 上执行，Windows 分支交叉编译通过；配置根目录本身仍需按实际安装版本核验，不能称已在 Windows 验证。 |
| P2 | 高级入口移除后，模型降级事件监听留在不再挂载的 LegacyApp；工作台用户仍收不到降级提示。 | 将唯一监听移到真正挂载的 App。前端测试通过 mock IPC 注册/分发事件验证 toast 和卸载清理；入口测试同时证明旧偏好不会打开高级页。不是实际 Tauri 或 Windows 事件验收。 |

准备阶段同时移除了“current 是任意 workspace provider 即信任文件变化”的宽泛豁免。该阶段只有代理启动，无需接受 live 文件变化；现在按原快照严格比较。新增回归证明即使存在工作台 current/历史指纹，也会拒绝外部修改。这收紧了上一轮报告的准备期间外部编辑窗口，不宣称已证明所有跨进程写入竞争均被消除。

对 Desktop 读写边界、Windows 目录选择、迁移/回滚和事件订阅做了独立只读安全复核，未发现修复引入的新增阻断问题。通知只显示供应商和模型 ID，不新增密钥、token、响应内容日志或持久化。

## 验证记录

- TypeScript、Prettier、Rust 格式与 diff 检查通过。
- 全量前端 85 个文件、538 项测试通过；专项 5 文件、38 项通过。事件缺失回归已观察 RED → GREEN。
- 前端整体覆盖率：行 55.94%、语句 55.35%、分支 53.60%、函数 48.22%。仍未达到仓库 80% 目标，没有通过排除旧文件隐藏缺口；Rust 未统计覆盖率。
- 全量 Rust 13 个测试程序、2113 项通过，2 项原有可选性能诊断 ignored。工作台专项 62/62、Desktop 专项 28/28 通过。测试使用隔离 home/DB、假凭据和真实 loopback fixture。
- macOS 与 Windows release all-targets Clippy 均以 `-D warnings` 通过。首次 macOS 检查发现新增权限测试使用十进制 `0`，已改为八进制 `0o000` 后重新冻结源码、完整验证和构建；中断的构建不作为交付产物。
- 合同测试 13 项及 IPC/翻译扫描通过；动态翻译人工检查提示保留。
- 本轮未改 `package.json`、pnpm/Cargo 锁文件或 Cargo 清单，复用同日上一轮只读审计结果：构建依赖 high 1、moderate 1，分别为 braces 和 postcss-selector-parser。该 JSON 标注为基线审计，不声称又完成了更新的在线审计。

证据在 `release/windows-review-evidence-20261019-r2/`。文件名带 `verified` 的全量日志与最终 Windows build/clippy 日志为最终结果；同时保留行为 RED、修复过程和中断构建日志。以最终 manifest 为准，不用早期失败日志冒充最终状态。

## 保留的限制

- Windows `Get-StartApps`、`tasklist` 仍无进程超时，可能阻塞处理。
- P2：Windows Desktop 的真实配置根目录仍需核验。当前实现沿用 LOCALAPPDATA，但 [MCP 官方文档](https://modelcontextprotocol.io/docs/develop/connect-local-servers) 将普通 Desktop 的 `claude_desktop_config.json` 放在 `%APPDATA%/Claude`。该文档不证明 3p/Store 的实际路径；没有目标机证据时，本轮不把另一类路径盲目套到 3p。当前路径 fixture 只证明不会误选邻居目录，不能证明配置必被目标客户端读取。
- 操作期间仍能进入连接编辑；该旧行为未扩展修改。
- macOS Claude Code 的全局运行检测会阻止打开第二个项目，而 Windows 未做相同检测；仍需明确 CLI 多项目与桌面重启的产品行为。
- Linux 默认工作台的窗口按钮问题仍未处理；本轮 Windows 保留系统窗口装饰。
- 未进行 Windows 实机安装、Store 启动、批处理执行、真实客户端或公司模型会话验收。安装包无 Authenticode 签名。前端单元测试、fixture、PE 检查与交叉编译不等同实机验收。

## 交付路径与来源

新包：`release/CC-Switch-3.92.0-Windows-x64-20261019-r2-setup.exe`，旁边有 `.exe.sha256` 与 `windows-build-manifest-2026-10-19-r2.json`。产品版本保持 3.92.0，以日期/r2 区分构建。开始本轮时，上一轮 Windows `.exe` 已不在 release 目录；本轮不删除旧产物，旧报告、清单、证据及 macOS 包保留。

使用现有 `bash scripts/build-windows-from-macos.sh`，复用 SDK/CRT、LLVM、cargo-xwin 和 NSIS 缓存，渲染器直接运行已安装的本地 Vite。不安装或更新依赖，不改全局配置，不关闭签名、完整性或 TLS 校验。

最终冻结 540 个源码、配置、脚本和测试输入；交付时核对哈希。证据目录额外保存对应 `source-snapshot.tar.gz`，便于以后对准确源码做增量比较。应用架构、版本资源、NSIS 标志、签名表、大小及 SHA-256 由交付脚本核对并写入 manifest。实验性交叉构建、updater bundle-type、NSIS 字符集与 Vite chunk 提示如实保留。

交付核对完成：安装包 5.97 MiB，SHA-256 为 `c4c7cfb44cb956d64bfe2aa2566dbae98c7af9c3c0624d279416600ff87872d6`。应用为 AMD64 PE32+ GUI、版本资源 3.92.0；NSIS 引导器为 PE32，签名表为空。构建期间 540 个输入摘要保持一致，上一轮 manifest 也保持原摘要。
