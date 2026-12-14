# Windows Codex/ChatGPT 工作台与路由证据报告

> 后续更新（2026-10-16）：本报告记录 Store 接入前的阶段性结果。当前已加入已核实的 Codex Store 身份检测与启动，并完成 Windows 交叉构建；最新状态以 [代码审查与交付记录](code-review-windows-2026-10-16.md) 为准。下文历史验证边界保留。

日期：2026-10-16

## 结论

本轮确认并修复了一个可复现的配置串线根因：工作台激活会把带 `ccSwitchWorkspace.connectionId` 的投影写入数据库，并把数据库 current 指向该投影；但代理请求上下文仍只读取旧的本地 settings current 指针。高级页留下旧指针时，Router 选择的是工作台 provider，而 forwarder 的“请求开始时 current provider”却记录为高级页 provider，造成路由/UI 状态判断使用两套 current 来源。

修复不是“历史工作台绑定永远优先”：只有数据库 current provider 确实是带非空工作台 `connectionId` 的投影时，`get_effective_current_provider` 才返回它；普通高级页 provider 仍按原本地指针优先规则工作，用户仍可明确从高级页切换。主页保存连接也没有被当成激活。

## 变更

- `src-tauri/src/settings.rs`
  - 工作台投影存在时，让有效 current resolver 返回数据库 current。
- `src-tauri/src/proxy/handler_context.rs`
  - RequestContext 改用同一 resolver，并把数据库错误显式返回；不再静默吞掉读取失败。
- `src-tauri/src/proxy/provider_router.rs`
  - 保留已有工作台 provider 的 request-local 禁用 failover 行为。
  - 新增真实 Router 回归测试，模拟高级页旧指针与数据库工作台 current 同时存在。
- `src-tauri/src/services/workspace_platform.rs`（工作区既有本轮候选改动，未回滚）
  - Windows 独立安装目录支持 `Codex.exe` 与当前 ChatGPT 承载的 `ChatGPT.exe`，版本目录按数字版本选择；进程检测使用精确 `tasklist` CSV image name；启动使用 `Command` 参数而非 shell 拼接。
  - fixture 只证明路径解析和安全参数构造，不证明 Windows 实机安装、Store 包或真实客户端启动。
- `docs/windows-workspace-routing-fix.md`
  - 本证据报告。

## 测试证据

### RED 限制

本轮接手时父 agent 的三个候选修改已经在脏工作区，且没有保留一个可直接回放的旧实现基线；我没有回滚用户/父 agent 改动来制造 RED，也没有把 fixture 初始化错误冒充成目标行为失败。新增回归第一次运行时确实失败，但失败是隔离 fixture 缺少 `business_workspace_v1` connection revision：

```text
called `Result::unwrap()` on an `Err` value: Conflict("connection revision is no longer available")
```

这条失败证明了测试前置协议被补齐的必要性，不是旧路由串线的行为级 RED。补齐 fixture 后，目标回归通过。由于没有在旧实现上获得可区分的行为级 RED，本报告不宣称完整 RED→GREEN 已完成；修复依据是代码追踪、统一 current resolver，以及回归对真实 `ProviderRouter::select_providers` 的断言。

### GREEN

```text
cargo fmt --all
cargo test --locked --offline workspace_projection_wins_over_stale_advanced_page_pointer -- --nocapture
cargo clippy --all-targets --locked --offline -- -D warnings
```

结果：目标回归通过，Clippy 通过（`Finished dev profile`，退出码 0）。完整 lib 测试也已执行：`1982 passed; 0 failed; 2 ignored`。完整输出日志：

`/Users/huangshawn/.hermes/cache/terminal-output/out-1792121653-80971-6650.log`

此前工作区平台专项过滤命令返回 0 tests（过滤器没有匹配嵌套测试模块），不能把它当作平台行为证据；完整 lib 测试确实执行并通过了 Windows fixture 测试，包括：

- `windows_desktop_detects_only_actual_codex_desktop_files`
- `windows_running_check_matches_exact_csv_image_name`
- `windows_launch_passes_paths_as_os_parameters_without_shell_arguments`
- `codex_detection_includes_chatgpt_bundle_alias`

## Windows 边界与未宣称事项

- 当前 macOS 主机未执行 Windows 实机安装、开始菜单、Microsoft Store/AppX、AUMID、`shell:AppsFolder` 启动、真实 ChatGPT/Codex 进程或真实模型请求验收。
- 当前实现仍只发现 `LOCALAPPDATA` 下约定的独立 `Programs/Codex`、`Programs/ChatGPT`（及版本目录）文件；Microsoft Store 包尚未实现安全发现/启动。因此不能向用户宣称“Windows 已安装 Codex/ChatGPT 一定已解决”。
- 没有启动真实客户端，没有读取密钥，没有改写用户真实客户端配置。
- 旧安装包不含本轮源码修改；本轮没有生成或宣称 Windows 安装产物。

## 建议的只读 Windows 诊断

在目标 Windows 机器上可先运行，不启动客户端、不读取认证文件：

```powershell
Get-Command codex, chatgpt -ErrorAction SilentlyContinue | Select-Object Name, Source
Get-Process Codex, ChatGPT -ErrorAction SilentlyContinue | Select-Object ProcessName, Path
Get-ChildItem "$env:LOCALAPPDATA\Programs\Codex", "$env:LOCALAPPDATA\Programs\ChatGPT" -Filter *.exe -Recurse -ErrorAction SilentlyContinue | Select-Object FullName
Get-StartApps | Where-Object { $_.Name -match 'Codex|ChatGPT' } | Format-Table -AutoSize
```

`Get-StartApps` 只能作为诊断证据；在实现 Store 激活前不能把显示名或未知 AUMID 硬编码成 Codex。下一步若要支持 Store，应读取当前用户 Start Apps/AppX manifest 的实际 AUMID，并验证包身份明确对应 Codex/ChatGPT 后再以结构化 shell 参数启动。
