# CC Switch（工作台版）

以**公司模型连接与四客户端路由**为核心的 CC Switch 桌面工作台：保存上游模型连接，为四个受管客户端分别配置主模型与有序备用降级链，执行连通性检查、原子配置写入与快照恢复，并提供本地协议转换代理与请求可靠性观测。保留 CC Switch 名称、应用标识（`com.ccswitch.desktop`）和数据目录 `~/.cc-switch`。

基于 farion1231/cc-switch（MIT，见 [LICENSE](LICENSE)）。完整架构、状态边界与交接说明见 [docs/handoff.md](docs/handoff.md)（历史 V6 精简记录见 [docs/trim-plan-v6-results.md](docs/trim-plan-v6-results.md)）。

[下载最新工作台版本（macOS Apple Silicon / Windows x64）](https://github.com/ShawnHuangyux/shawn-switch/releases/latest) · [查看本轮回归测试](docs/workspace-stability-round2-2026-12-14.md)

## 当前核心能力

- **默认入口**：[src/App.tsx](src/App.tsx) 默认挂载 `BusinessWorkspace` 工作台、深链导入对话框与模型降级通知（`LegacyApp` 仅保留代码，无工作台入口）。
- **受管客户端（4 端）**：`Claude Code`（`claude`）、`Codex`（`codex`）、`Claude Desktop`（`claude-desktop`）、`Hermes`（`hermes`）。
- **连接与协议**：支持 `Messages`、`Chat Completions`、`Responses` 上游协议与修订管理，跨协议或启用降级策略时由本地代理自动转换；支持 `ccswitch://` 深链导入。
- **主备模型与降级**：支持列表拉取或手填模型 ID，按客户端配置主模型与有序备用链（每份策略最多 10 条链，每链含主模型最多 5 个模型），模型级降级与熔断独立于供应商级熔断。
- **应用、启动与恢复**：支持批量应用、取消与仅重试失败项；写入前校验快照，恢复前校验修订、操作 ID 与文件指纹，外部修改触发差异保护。
- **可观测与偏好**：内置绑定状态、请求证据、模型延迟与路由事件面板；支持主题、托盘、开机/静默启动及配置与日志目录设置。

## 本地开发与验证

Node.js 基线见 [.node-version](.node-version)（`22.12.0`），pnpm 使用 [package.json](package.json) 声明的 `10.12.3`，Rust 使用 [rust-toolchain.toml](rust-toolchain.toml)（`1.95`）。不要关闭包完整性、签名或 TLS 验证。

```bash
pnpm install --frozen-lockfile
pnpm typecheck
pnpm test:unit
node --test scripts/check-trim-contract.test.mjs
node scripts/check-trim-contract.mjs
pnpm format:check
cargo fmt --manifest-path src-tauri/Cargo.toml --all -- --check
cargo test --manifest-path src-tauri/Cargo.toml --locked
cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings
```

开发调试与构建：

```bash
pnpm dev      # Tauri 桌面联调（单独 pnpm dev:renderer 缺少原生 IPC）
pnpm build    # 构建当前平台安装包，产物在 src-tauri/target/release/bundle/
```

macOS 交叉构建 Windows x64 NSIS 见 [scripts/build-windows-from-macos.sh](scripts/build-windows-from-macos.sh)；浏览器夹具回归见 [tests/e2e/README.md](tests/e2e/README.md)。macOS 个人构建使用完整资源封装的 ad-hoc 签名，未经 Apple 公证；系统若阻止首次打开，可在「系统设置 → 隐私与安全性」允许打开。

## 注意

- 数据库 schema 为本 fork 的 v19，与上游同编号版本含义不同，**不要让上游版本的 CC Switch 打开 `~/.cc-switch`**。数据库版本不兼容时，从 `~/.cc-switch/backups/` 恢复迁移前的自动备份。
- `origin` 指向私有仓库 `ShawnHuangyux/shawn-switch`；`upstream` 指向上游仓库 `farion1231/cc-switch`（已配置 `pushurl = DISABLED`），**不要向 `upstream` 推送**。如需从上游取修复，只按需 cherry-pick 与路由相关的提交并跑全套检查。
