# 代码变更审查与 Windows 安装包（2026-10-19）

本次以 `release/windows-build-manifest-2026-10-16.json` 的源码 SHA-256 清单作为上次交付基线。开始时有 4 个已记录源码输入发生变化：`services/proxy.rs`、`services/workspace.rs`、`services/workspace_activation_tests.rs`、`services/workspace_platform.rs`。其他已记录构建输入与上次一致。没有把整个未提交工作区都当作本轮新增变更；保留用户修改，未提交或推送。

## 审查结果与修复

| 优先级 | 问题及影响 | 处理与验证 |
| --- | --- | --- |
| P1 | Windows 手工 `cmd.exe /D /S /C` 加 `.arg(executable)` 使用普通 argv 转义，不能保证批处理路径按 cmd 规则引用。安装路径含空格或 `&` 时可能启动失败或被解析为命令。 | 改为直接 `Command::new(executable)`，由 Rust 1.95 的 Windows 后端处理 `.cmd/.bat` 专用引用；项目目录仍作为 `current_dir`，CLI 保留新控制台。新增回归先失败再通过；跨平台平台测试 12 项通过。Windows 专属临时假 `.cmd` 行为测试已编译，尚未在 Windows 执行。 |
| P1 | Codex 新增的“保留所有缺失顶层字段”会继承旧 `profile` 选择器、供应商路由或凭据。目标配置有意省略字段时也会被补回，可能使新供应商配置受旧路由影响。 | 不继承活动 profile 选择器、模型/供应商/endpoint/认证/HTTP header 等路由字段；主题、项目信任、MCP 及未激活的 profile 定义继续保留。回归覆盖官方形状与工作台形状的新配置，先复现旧 profile 被带入，再验证修复。 |
| P1 | Codex 工作台统一走代理后，仅提前检查 TOML，未检查已有 `auth.json`。配置不存在、认证 JSON 损坏时会先创建新配置、改 current，再失败并留下恢复状态。 | 在任何绑定/代理/文件变更前验证认证 JSON 及根节点对象类型。新增回归覆盖畸形 JSON 与数组，失败保持原文件和供应商指针，且不产生恢复事故；已观察 RED → GREEN。 |

当前 Codex 统一本地路由、配置缺失时独立初始化认证文件、Desktop 网关保活行为已保留。另加旧原生 Responses 绑定迁移回归：新模型通过本地代理、保留 projects，恢复后配置和认证文件逐字节还原，数据库和本地 current 均回到旧绑定。

批处理修复核对了 [Rust 1.95.0 Windows 进程实现](https://github.com/rust-lang/rust/blob/1.95.0/library/std/src/sys/process/windows.rs)：Rust 检测批处理扩展名并使用专用命令行构造。另有独立安全复核，未发现本轮修复带来的新增高优先级问题。没有启动真实客户端、读取真实密钥或请求真实模型服务。

## 验证

- TypeScript、Prettier、Rust 格式及 `git diff --check` 通过。
- 前端 85 个测试文件、536 项测试通过。行覆盖率 55.71%、语句 55.14%、分支 53.52%、函数 47.86%；全项目仍未达到 80%，Rust 未测覆盖率。
- Rust 全量 13 个测试程序、2105 项通过，2 项原有可选性能诊断 ignored。初轮沙箱禁止回环端口导致 fixture 失败，允许隔离测试使用本地端口后，最终完整测试通过；没有删除断言或跳过失败测试。
- macOS 及 Windows release all-targets Clippy 均以 `-D warnings` 通过。
- 合同单元测试 13 项通过，IPC/翻译合同扫描通过；动态翻译人工核验提示保留。
- 只读依赖审计仍为构建依赖 high 1、moderate 1，分别为 `braces@3.0.3` 与 `postcss-selector-parser@6.1.3`。当前审计已提供 braces >=3.0.4 的修补版本；本轮依赖清单和锁文件与上次安装包一致，未扩展依赖升级范围。完整 JSON 存于证据目录。

## 尚待处理与验证边界

- P2：Windows `Get-StartApps`、`tasklist` 仍使用无超时的同步进程查询，系统查询挂起会阻塞处理。
- P2：新增“已运行则拒绝打开”用于提示重启，但 macOS 的 Claude Code 全局进程检测也会阻止打开第二个项目；Windows 却未检测 Claude Code，行为不一致。需进一步明确 CLI 多项目与桌面重启提示的产品行为，本轮未擅自改变该限制。
- 上次报告的外部编辑指纹窗口、默认工作台缺少降级 toast、Linux 窗口按钮问题仍保留，详见 2026-10-14/16 报告。源码检查和交叉编译不代表这些行为已在真实客户端验收。
- 无 Authenticode 签名；未进行 Windows 实机安装、Store 激活、批处理执行或真实公司模型会话验证。

## 交付

安装包位于项目 `release/CC-Switch-3.92.0-Windows-x64-20261019-setup.exe`，旁边有 `.exe.sha256` 和 `windows-build-manifest-2026-10-19.json`。版本沿用 3.92.0，以日期区分构建。开始本轮时，旧 Windows `.exe` 已不在 release 目录；没有删除旧文件，旧清单、证据和现有 macOS 包保留。

执行 `bash scripts/build-windows-from-macos.sh`，复用现有 cargo-xwin、Windows SDK/CRT、LLVM、NSIS。由于本机全局 pnpm 已变为 11.18.0，会尝试引导项目指定的 10.12.3，本次脚本通过临时 Tauri config 直接调用现有 `node_modules/vite/bin/vite.js build`。不更改项目默认配置或全局包管理器，不安装依赖，不关闭签名、完整性或 TLS 校验。

构建前冻结 539 个源码、配置、脚本和测试文件；交付时重新核对摘要，全部保持一致。包内应用已确认是 AMD64 PE32+ GUI，NSIS 引导器为 PE32，版本资源为 3.92.0。安装包大小 6.28 MiB，SHA-256 为 `75eb25591f1ece75dae8779d6a2ad3021ca03df8aa0c2c9bad84d818ce2f5b75`。最终大小、摘要和 PE 检查记录在同日期 manifest 与 `release/windows-review-evidence-20261019/`。构建中的交叉编译、updater bundle-type、NSIS 字符集和 Vite chunk 提示保留，不宣称输出零警告。
