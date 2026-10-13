# CC Switch（个人自用极简版）

个人自用的 CC Switch 精简构建：以**模型路由与模型降级**为核心，保留下列认证、配置与验证能力。不对外分发，保留 CC Switch 名称、应用标识（`com.ccswitch.desktop`）和数据目录 `~/.cc-switch`。

基于 farion1231/cc-switch（MIT，见 [LICENSE](LICENSE)）。

## 保留的功能

- **应用**：Claude Code、Codex、Claude Desktop
- **路由核心**：供应商增删改与切换、CLI 配置写入、通用配置片段、托盘快速切换；本地代理与接管、故障转移队列、熔断、整流器、全局出站代理
- **模型降级**：全局降级阶梯、模型降级健康度面板（`model_route_health`）、预算/深度配置
- **认证中心**：Codex OAuth 多账号、GitHub Copilot、xAI OAuth
- **附属**：`ccswitch://` 供应商链接导入、连通性检查、本地导入导出与备份、端点测速、只读环境变量冲突提示
- **预设**：仅官方（`official`）、国内厂商官方（`cn_official`）、云厂商（`cloud_provider`）以及托管 OAuth 预设
- **界面语言**：简体中文、English

## 已移除

Skills / MCP / Prompts 管理、会话管理器、Profiles、CLI 工具安装器、WebDAV/S3 云同步、Universal Provider、会话日志用量导入；OpenCode / OpenClaw / Hermes / Pi / Gemini CLI / Grok Build 的管理入口；全部余额/额度/订阅查询与托盘用量后缀；用量面板（请求日志、统计、趋势、定价、models.dev 同步——代理仍照常写入 `proxy_request_logs`）；第三方中转预设与推广；自动更新与上游链接；日文、繁体中文界面。Gemini/Grok 客户端后端已正式退役，旧枚举、数据库行和路由协议兼容保留；前端受管类型仅含三个应用，简体中文和英文各 859 个键。现有费用参数和后端费用日志继续保留。完整清单见 [CHANGELOG.md](CHANGELOG.md)。当前交付入口为 [V6 执行记录](docs/trim-plan-v6-results.md)，V4/V5 文档中的数字为历史快照。

## 构建

Node.js 基线见 `.node-version`（22.12.0），pnpm 使用 `package.json` 声明的 10.12.3，Rust 使用 `rust-toolchain.toml`。不要关闭包完整性、签名或 TLS 验证。

```bash
pnpm install --frozen-lockfile
pnpm build
```

产物在 `src-tauri/target/release/bundle/`（macOS 为 `macos/CC Switch.app` 与 `dmg/`）。已关闭 updater 产物；个人构建使用完整资源封装的 ad-hoc 签名，不需要签名私钥。没有 Apple 公证；系统若阻止首次打开，可在「系统设置 → 隐私与安全性」允许打开。

只读精简合同检查（invoke 注册、en/zh 文案及占位符）：

```bash
node --test scripts/check-trim-contract.test.mjs
node scripts/check-trim-contract.mjs
```

脚本会列出动态翻译，变更对应值的 producer 时应人工核验；同一检查已接入 CI。

开发调试：

```bash
pnpm dev
```

## 注意

- 数据库 schema 为本 fork 的 v19，与上游同编号版本含义不同，**不要让上游版本的 CC Switch 打开 `~/.cc-switch`**。数据库版本不兼容时，从 `~/.cc-switch/backups/` 恢复迁移前的自动备份。
- `origin` 指向上游仓库，**不要向 `origin` 推送**；如需从上游取修复，只按需 cherry-pick 与路由相关的提交并跑全套检查。
