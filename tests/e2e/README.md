# 工作台浏览器流程验收

草稿与协议回归：执行 `tests/e2e/workspace-drafts-protocol.playwright.js`，验证 A/B 草稿隔离、重新挂载恢复最后选择、协议保存参数及异常提示随连接切换清理。重新挂载保留模拟后端状态；不是实际桌面程序重启。各独立场景开始时清理专用草稿缓存，避免夹具连接 ID 重用造成干扰。

绑定状态回归：执行 `tests/e2e/workspace-binding-status.playwright.js`，在 1000×650 窗口中验证编辑 Codex 模型时仅保存草稿，点击卡片后单独应用 Codex 配置，再按运行状态确认重启或直接打开。夹具支持多个连接和递增修订；同样仅模拟 IPC。

连接编辑回归：执行 `tests/e2e/workspace-connection-edit.playwright.js`，覆盖取消编辑、取消新建、保存同一连接后主模型与备用模型保留，并核对应用的模拟 IPC 参数。使用下述同一个 Vite 夹具与 Playwright MCP 执行方式；不调用真实模型或客户端。

此夹具在真实 Chromium 中渲染生产 `BusinessWorkspace` React 组件，通过可审计的 `window.__TAURI_INTERNALS__.invoke` mock 检查 UI 与 IPC 参数。顶端始终显示“UI 模拟验收”标记。没有真实 Tauri 后端、Windows 客户端、公司模型请求、effort 选择器或真实模型回复，不能替代实机验收。

从仓库根目录启动现有 Vite，无需安装依赖：

```sh
mkdir -p release/workspace-browser-evidence-20261104
node node_modules/vite/bin/vite.js --config tests/e2e/workspace-vite.config.ts
```

服务器只监听 `127.0.0.1:4317`。打开 `/tests/e2e/workspace-harness.html`。使用已连接的 Playwright MCP 执行 `browser_run_code_unsafe`，`filename` 指向仓库内 `tests/e2e/workspace-journey.playwright.js` 的绝对路径。该文件是工具要求的函数表达式，末尾不能添加分号；截图路径相对于 MCP 的仓库工作目录。

自动操作并断言：保存 Responses 连接 → 手动刷新模型列表 → Codex 选择 company-model → 模拟一次验证超时 → 确认失败后释放按钮和清除进行中文案 → 重试成功 → 应用 → 模拟提交后状态读取失败，禁止再次应用或沿用旧状态打开 → 重新读取状态恢复 → high 未通过时明确展示标准模式与实机任务待验收提示 → 刚配置且需要重启的客户端可批量打开 → 记录 Codex 的 restart=true 启动请求。保存、模型、验证、应用和启动的参数均检查。验证过程中通过显式 gate 检查连接编辑锁，不依赖短暂等待。

结果和截图输出到 `release/workspace-browser-evidence-20261104/`。`ipc-audit.json` 是浏览器中捕获的调用记录，仅含测试专用假密钥。生产代码没有为此测试增加后门。脚本返回的 `assertions` 按实际通过的断言动态计数。

自动模型降级专项：以同一方式执行 `tests/e2e/workspace-fallback.playwright.js`，验证开启降级、添加两级备用模型、应用时的 IPC 顺序、状态刷新后的配置回显，以及关闭降级后的应用参数。夹具会在应用后回传对应策略。此测试同样仅覆盖真实 React 组件与模拟 IPC；后端请求降级由 `src-tauri/tests/proxy_model_fallback.rs` 的本机 HTTP 集成测试验证。

模型路由可观测回归：执行 `tests/e2e/workspace-reliability.playwright.js`，覆盖已应用主备顺序、最近备用/主模型响应、按连接及修订隔离、草稿不改变已应用状态、读取失败保留并标注旧记录、刷新恢复、组件重新挂载读取历史，以及 540px 窄屏与暗色截图。断言读取记录不会应用配置或启动客户端。夹具提供 `reliabilityRecords` 和 `failReliability` 注入点；证据均为模拟 IPC，不能证明真实模型服务行为。截图位于 `output/playwright/workspace-reliability-*.png`。
