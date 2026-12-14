# Windows Codex/ChatGPT Store 入口与工作台路由修复

> 后续审查与构建更新（2026-10-16）：本记录早于编译缺陷和模型降级闭环修复。当前 Mac 的现有 SDK 已成功用于 Windows x64 交叉构建，本文关于“缺少 SDK、必须 Windows runner 构建”的边界已过时。最新验证、Store 身份筛选和安装包见 [代码审查与交付记录](code-review-windows-2026-10-16.md)。

## 本轮确认

用户 Windows PowerShell 的只读诊断输出确认：

    Name     AppID
    ChatGPT  OpenAI.Codex_2p2nqsd0c76g0!App

这是 Microsoft Store/AppX 入口，不是 `LOCALAPPDATA\\Programs\\ChatGPT\\ChatGPT.exe`。此前仅扫描普通 exe 的检测必然漏掉它。

## 实施变更

- `src-tauri/src/services/workspace_platform.rs`
  - 增加 Start Apps 的安全解析器。
  - 按客户端名称与 OpenAI.Codex AUMID 识别 Store 版 ChatGPT/Codex。
  - 保留独立 `Codex.exe` 与新版 `ChatGPT.exe` 的普通安装检测。
  - 新增 Store AUMID 和异常行回归测试。
- `src-tauri/src/services/workspace.rs`
  - Windows 工作台状态检测在普通 exe 不存在时查询 PowerShell `Get-StartApps`。
  - Windows Store 客户端通过 `explorer.exe shell:AppsFolder\\<AUMID>` 启动；AUMID 来自当前机器查询，不硬编码用户机器路径。
  - Windows 进程检测支持 `Codex.exe` 与 `ChatGPT.exe`。
- `src-tauri/src/settings.rs`
  - 当数据库 current 确实是工作台投影时，effective current resolver 优先返回工作台投影，避免高级页旧指针覆盖工作台。
- `src-tauri/src/proxy/handler_context.rs`
  - 请求上下文使用同一个 effective current resolver，错误显式传播，不再读取旧 settings 指针。
- `src-tauri/src/proxy/provider_router.rs`
  - 已有真实 Router 回归测试覆盖“高级页旧指针 + 工作台数据库 current”。

## 验证

- Rust lib 测试：1985 passed，0 failed，2 ignored。
- `cargo fmt`：通过。
- Windows 平台逻辑测试包含：
  - `windows_desktop_detects_only_actual_codex_desktop_files`
  - `windows_store_codex_entry_resolves_chatgpt_aumid`
  - `windows_store_parser_rejects_malformed_rows`
  - `windows_running_check_matches_exact_csv_image_name`
  - `windows_launch_passes_paths_as_os_parameters_without_shell_arguments`
- 工作台路由回归：`workspace_projection_wins_over_stale_advanced_page_pointer` 通过。
- 之前完整 Clippy：通过；本轮 Windows Store 逻辑改动后需要在 Windows runner 再跑一次完整 Clippy。

## 诚实边界

- 当前 macOS 没有 Windows MSVC SDK；`cargo check --target x86_64-pc-windows-msvc` 在 C 依赖编译阶段失败，原因是 macOS clang 缺 Windows 标准头（如 `stdlib.h`），不是 Rust 逻辑错误。
- 未在真实 Windows 机器上运行本次新构建；未验证 Store AUMID 启动权限、企业策略、Windows PowerShell 执行策略或实际客户端响应。
- Windows 安装包必须在 Windows runner/Windows 机器上重新构建，旧安装包不含本轮修改。
- `Get-StartApps` 查询只读取应用名称和 AUMID，不读取账号、Key 或模型配置。

## Windows 实测后的预期

安装包含本轮修改的 Windows 包后：

1. 工作台状态应将 Codex/ChatGPT 显示为已安装。
2. 主页“打开”应通过 Store AUMID 启动 ChatGPT/Codex。
3. 工作台已激活时，请求应使用工作台连接和模型，不再被高级页旧 current 指针覆盖。
4. 如果仍走旧模型，应提供新的 diagnostics 输出和实际请求日志中的 provider/model（脱敏后），再继续追踪客户端自身缓存或 live 配置覆盖。
