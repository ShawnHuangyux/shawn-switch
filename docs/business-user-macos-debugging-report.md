# 业务人员版方案：本轮调试记录

日期：2026-10-13。范围：S0 基线核验、§3.4 现有 Desktop 网关生命周期缺陷。不是 S1–S7 全方案实现或发布验收。

## 基线与边界

- 保留既有未提交 AuthSettingsPanel、SettingsPage、locale、测试修改和 AuthCenterPanel 删除；没有提交、推送、覆盖安装或改真实客户端配置。
- Node 实测 v26.7.0（兼容验证版本，非方案声明 v22.12.0）；pnpm 10.12.3；Rust 1.95.0。
- `pnpm install --frozen-lockfile --offline` 退出 0；未修改 lockfile。联网 registry 重取及独立新环境安装未验证。
- `pnpm typecheck`、`pnpm format:check`、`pnpm build:renderer` 退出 0。
- `pnpm test:unit --coverage`：80 文件、500 测试通过。整体 lines 54.05%、statements 53.48%、functions 45.91%、branches 52.37%，未达到 80% 目标；未排除旧文件制造达标。
- trim contract 13 测试通过，仓库扫描 PASS。动态翻译仍有需人工审查项。
- renderer 构建有大 chunk 警告，不等于原生构建/真实使用证明。

## 根因

1. `lib.rs` 启动恢复只检查 claude/codex CLI takeover；无 CLI 时提前返回，Desktop Proxy 供应商不能恢复共享网关。
2. `services/proxy.rs` 关闭最后一个 CLI takeover 只检查 CLI enabled，误停仍供 Desktop 使用的共享网关。

独立只读审查确认上述生产路径。未把 Desktop 加入 `supports_local_proxy()`，没有创建 Desktop CLI takeover/backup。

## 修复

- `claude_desktop_config.rs`：新增共享需求解析器 `requires_local_gateway`，与路由一致使用 effective-current-provider，排除官方及 Direct。
- `lib.rs`：CLI 恢复/补偿后独立恢复 Desktop 网关。失败记录错误，不删除 current 或重写 profile。
- `services/proxy.rs`：无 CLI takeover 时仍检查 Desktop 网关需求；解析失败保留运行服务并返回错误；停止失败不吞错。
- 暂以当前第三方 Proxy 供应商表示 Desktop 需求；手动停止只影响本次会话，下次启动自动恢复。后续 ClientBinding 必须替换为明确的期望启用状态。

## 测试批准及 RED/GREEN

协调者批准仅新增生命周期回归及边界测试，原因：此前测试不调用真实启动恢复，无法发现 Desktop-only 故障。不削弱或修改现有测试断言。

两个核心回归先运行旧生产代码：

- `cargo test --manifest-path src-tauri/Cargo.toml --lib desktop_only_startup_restores_real_gateway_without_cli_takeover`：退出 101，失败 `Desktop-only startup must restore the gateway`。
- `cargo test --manifest-path src-tauri/Cargo.toml --lib desktop_gateway_survives_disabling_last_cli_takeover`：退出 101，失败 `Desktop demand must keep the shared gateway running`。

初次 RED 清理阶段因服务未运行报错，随后仅使清理按实际运行状态执行，保留核心断言，再跑确认上述行为级 RED；没有用清理错误代替故障复现。

GREEN：`cargo test --manifest-path src-tauri/Cargo.toml --lib desktop_`，44 测试通过。

新增测试直接调用生产启动恢复及 CLI 接管函数，实际 loopback TCP 连接，不使用前端 mock；检查 CLI enabled 和 backup 不被伪造。边界覆盖：无供应商、Direct、官方带 Proxy 元数据、本地 current 优先、失效 current 回落、端口冲突（macOS 实际 profile 文件保持原字节）。边界测试作为修复后补充回归，不冒称逐项 RED。

最终回归：

- `cargo fmt --check --manifest-path src-tauri/Cargo.toml`：退出 0。
- `cargo clippy --manifest-path src-tauri/Cargo.toml --all-targets -- -D warnings`：退出 0。
- `cargo test --manifest-path src-tauri/Cargo.toml`：合计 2046 passed，0 failed，2 ignored；其中 lib 1939 passed。
- `git diff --check`：退出 0。
- 对本轮记录的真实 Claude Code/Codex/CC Switch/Claude Desktop 配置文件，仅比较 SHA256，不输出文件内容；前后未变化。

## 未完成/限制

- 共享 Connection/Binding、工作台、启用事务、迁移及新发布包未实现；当前不是全方案验收通过。
- 启动服务与真实端口可连接不证明模型回答成功。公司网关及三个真实客户端文本/工具调用、多个客户端并行和五位非技术人员测试仍待验收。
- 现有 Desktop profile 指向的地址/端口漂移未在本轮自动修复；启动不擅自覆盖 profile。端口 0 仅用于隔离测试，旧 profile 不会自动跟随随机端口。
- Rust 集成测试 support 使用跨进程共享临时目录存在并行隔离风险；本轮完整串行 Cargo 基线无失败，未修复该测试基础设施问题，不能声称已稳定复现。
- 原生 App/DMG 构建、挂载安装、Developer ID/公证未执行；不重新标记现有 V6 产物为本轮交付。
- 独立复核完成：无 blocker；reviewer 只读检查三处 Rust diff，并独立执行 `cargo test --lib desktop_`，44 passed、0 failed。确认测试调用生产恢复/接管路径及真实 TCP，无 mock 自证。reviewer 未独立复跑 RED；RED 为协调者本轮实跑证据。
- 非阻断观察：effective-provider 查询可清理失效本地 current；Desktop 手动停服务为仅本会话语义，重开会恢复，需后续业务 UI 明示。
