# 模型备用与路由记录

工作台的每个已应用客户端展示自动备用状态、已应用的主备顺序、最近响应模型，以及可展开的路由记录。编辑模型或备用链不会改变此处状态，只有应用成功后才更新配置摘要。

## 证据边界

- 路由记录来自代理实际接受上游响应的路径；流式响应可能随后失败，因此不表示完整任务成功。
- “最近响应来自主模型”只说明该次请求，不承诺熔断已恢复或所有并发请求都使用该模型。
- 备用原因显示“优先路由不可用或暂缓”；目前未细分超时、熔断或服务错误，不推断具体原因。
- 记录按应用、连接、修订和实际应用操作对应的 provider 隔离；不读取模型草稿。
- 记录保存在进程内有界队列，重新挂载界面仍可读取，重启 CC Switch 后清空。没有记录不代表健康。
- 每 15 秒在页面可见时刷新，也支持手动刷新。读取失败时标明旧结果，不伪装实时状态。
- 不保存请求内容、回复内容、地址或密钥。

## 验证

新增组件测试覆盖无记录、备用响应、主模型响应、读取失败与重试、切换绑定时丢弃迟到结果，以及未应用配置。浏览器夹具使用生产 React 组件和模拟 IPC，验证原有配置/应用/启动流程与新增路由记录交互；它不代表真实模型或客户端实机验收。

前端测试命令：

```sh
node node_modules/vitest/vitest.mjs run
node node_modules/typescript/bin/tsc --noEmit
node node_modules/vite/bin/vite.js build
```

新增面板覆盖率：

```sh
node node_modules/vitest/vitest.mjs run tests/components/WorkspaceReliabilityPanel.test.tsx --coverage --coverage.include=src/components/workspace/WorkspaceReliability.tsx
```

## 浏览器回归（2026-11-12）

在最终 `expectedOperationId` 接口和配置待确认显示修复之后，使用真实 Chromium 渲染生产 React 组件、模拟 Tauri IPC，以下 7 套脚本全部通过：

| 脚本（`tests/e2e/`） | 结果 | 覆盖 |
| --- | --- | --- |
| `workspace-journey.playwright.js` | PASS，20 个断言 | 验证失败与重试、应用后状态读取失败、禁止重复应用和旧状态启动、恢复读取、启动 IPC |
| `workspace-fallback.playwright.js` | PASS，7 个断言 | 启用/禁用降级、主备顺序、应用参数、状态回显 |
| `workspace-binding-status.playwright.js` | PASS | A 已应用后编辑 B，启动仍用 A；显式应用后切换到 B |
| `workspace-connection-edit.playwright.js` | PASS | 取消编辑/新建、保存同一连接保留主备草稿、应用参数 |
| `workspace-drafts-protocol.playwright.js` | PASS | A/B 草稿隔离、重新挂载恢复选择、协议保存与报错指引 |
| `workspace-hermes.playwright.js` | PASS，8 个断言 | Hermes 主备配置、启动请求、禁用备用 |
| `workspace-reliability.playwright.js` | PASS，14 个断言 | 已应用主备顺序、主/备用响应记录、连接和修订隔离、操作 ID 绑定、草稿隔离、读取失败及恢复、重新挂载历史、540px 无横向溢出、读取无应用/启动副作用 |

新专项的页面等待也验证了空记录、主/备用响应和错误提示出现；上表数字仅统计脚本明确计数的断言。另三套旧脚本未输出断言数，因此不推算总数。

截图：

- `output/playwright/workspace-reliability-desktop-dark.png`：1000×760 暗色桌面，展开路由记录。
- `output/playwright/workspace-reliability-dark.png`：暗色可靠性区域。
- `output/playwright/workspace-reliability-narrow.png`：540px 窄屏可靠性区域。

已视觉检查暗色桌面截图，记录文字可读；展开记录需要在已有内容区滚动。修复了旧 journey 脚本期待“未打开真实 Codex”、但夹具已返回“未打开真实客户端”的过时文案断言，保留 `appId=codex`、`restart=true` 等实际 IPC 检查。

边界：以上是浏览器与模拟 IPC 回归；没有请求真实模型、启动真实客户端或运行原生 Tauri 窗口，不能替代实机端到端验收。

### 前端验证结果

- 全量 Vitest：95 个文件、637 项通过；其后新增的 IPC 操作 ID 参数测试通过（API 专项 3 项通过），合计 638 项。
- 新面板 8 项测试；语句覆盖率 93.61%、分支 91.22%、函数 88.88%、行 97.56%。该覆盖率仅针对新增面板，不代表全仓覆盖率。
- TypeScript 类型检查、Vite 生产构建通过；构建保留 bundle 超过 500 kB 的体积提示。
- 独立审查修复了配置待确认时误显示已开启，以及相同连接/修订重新应用时的操作代际隔离问题。
- 当前环境 pnpm 版本切换的签名查询因网络失败未能启动；使用仓库已安装的 Vitest、TypeScript、Vite 入口完成上述检查，未绕过签名校验或安装依赖。

### 后端验证结果（2026-11-12）

- `cargo test --manifest-path src-tauri/Cargo.toml --lib model_observations -- --test-threads=1`：新增 3 项全部通过；先用空实现运行，3 项均按预期失败，再实现通过。覆盖有界记录、应用/连接/修订/provider 代际隔离、主备响应、未知模型不误报主模型及输出不含假密钥。
- `cargo test --manifest-path src-tauri/Cargo.toml --test proxy_model_fallback -- --test-threads=1`：16 项集成回归全部通过，覆盖实际本地 HTTP 路由、流式错误、备用链、熔断与延迟降级。
- `cargo test --manifest-path src-tauri/Cargo.toml --lib http_requests_degrade -- --test-threads=1`：4 项全部通过；Claude、Codex、Claude Desktop、Hermes 使用本地 HTTP 假服务执行主备切换、恢复探测与禁用。新增断言检查实际接受响应的模型与记录一致，失败尝试不冒充响应成功。
- `cargo test --manifest-path src-tauri/Cargo.toml --lib services::workspace:: -- --test-threads=1`：124 项中 122 通过、1 失败、1 原有忽略。忽略项是需要真实公司服务凭据的 live probe，本轮未运行。新增工作台激活后读取记录、错误应用/修订/操作 ID 隔离断言通过。
- 唯一失败为 `hermes_chat_binding_falls_back_and_restores`：Chat 连接激活时返回 `MODEL_RESPONSE_ERROR`。隔离复跑和临时移除本次唯一 forwarder 观测 hook 的对照均同样失败；该失败不由新增记录 hook 引入，尚未定位原有 Chat → Responses 验证问题的完整原因。未修改断言或标记跳过。对照后已恢复 hook。
- 最初本地 HTTP 端口绑定被沙箱拒绝；获准提升后执行上述本地假服务回归，未调用真实模型、凭据或真实客户端。

记录队列最多保留本进程全局最近 100 条主备模型响应；其他客户端的记录也会占用此容量。无降级证据且响应模型不等于已应用主模型的请求不会被误记为主模型。读取同时核对客户端绑定操作 ID 与完整 provider 标识，防止同连接同修订重新应用期间读取错代记录。

恢复 hook 后，最终复验 `cargo test --manifest-path src-tauri/Cargo.toml --lib fresh_validation_is_reused_but_final_proxy_path_is_still_verified -- --test-threads=1` 通过（1 项），确认实际工作台代理响应仍会进入观测记录，操作 ID 隔离仍成立。
