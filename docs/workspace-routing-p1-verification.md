# 工作台路由 P1 升级与验收

2026-11-21，macOS arm64。工作台客户端卡片现在分别显示最近请求和最近一次延迟状态变化。主备都实际尝试并失败时，卡片给出失败原因和一个下一步操作。取消、预算截止、全部暂缓各有独立摘要。

## 行为验收

| 场景 | 验收结果 |
| --- | --- |
| 主模型 A 超时，备用 B 开始响应 | 本机 HTTP 上游依次收到 A、B。卡片数据只生成一个请求结果，首选路由原因是超时。 |
| A 在冷却期，继续请求 | 上游只收到 B。事件含一次发送、一次跳过，并保留 A 的冷却原因。 |
| 恢复探测 | 首次达标只报告探测进展。第二次满足状态机条件后，单独记录该模型、该路由分组退出延迟冷却的时间。 |
| 主备全败、总预算截止、全部暂缓 | 三者分别验证了发送两次、发送一次和零次发送。只有候选覆盖完整的首种情况显示主备均已尝试并失败。 |
| 整流器重试与底层重发 | 本机服务核对了整流成功和失败。原始 HTTP 头传输失败后重发的用例中，TCP 服务收到两次 POST，工作台记录两次发送和一个最终结果。 |
| 取消及断流 | 发送前后取消分别保留零次、一次发送。响应开始后的流读取失败保留已接受响应的记录。 |
| 归属、留存与兼容 | 同模型切换供应商、显式选择其他模型、跨绑定扫描、同修订重新应用均有隔离断言。内存队列上限 100 个事件，每次请求最多 8 条明细。旧调用方的 records 保留已接受响应，新卡片可读取缺少 events 的旧载荷。 |
| 只读操作 | 读取、刷新、展开详情、定位模型编辑和打开诊断均不触发模型请求或重新应用。专测核对了失效本地供应商指针在查看卡片后仍保留。 |
| 前端读取错误 | 同绑定的旧数据在读取失败及重试等待期间带上次读取标识。切换绑定立即清空；旧 IPC 晚到不会覆盖新绑定。 |

## 代码范围

| 位置 | 主要文件 |
| --- | --- |
| 代理请求与传输 | `src-tauri/src/proxy/forwarder.rs`、`hyper_client.rs`、`request_evidence.rs` |
| 路由规划、状态变化和内存存储 | `src-tauri/src/proxy/model_fallback.rs`、`model_latency.rs`、`model_observations.rs` |
| 工作台只读查询 | `src-tauri/src/services/workspace.rs`、`src-tauri/src/settings.rs`、`src/lib/api/workspace.ts`。复用原有 workspace_reliability IPC。 |
| 卡片与交互 | `src/components/workspace/WorkspaceReliability.tsx`、`WorkspaceRouteEvents.tsx`、`routeEventPresentation.ts`、`BusinessWorkspace.tsx` |
| Rust 专项测试 | 上述规划器及延迟模块内的单测，以及 `model_observations_tests.rs`、`request_evidence_tests.rs`、`route_evidence_http_tests.rs`、`model_latency_forward_tests.rs`、`model_latency_review_tests.rs`、`services/workspace_receipt_tests.rs` |
| 前端与浏览器测试 | `tests/components/BusinessWorkspace.test.tsx`、`WorkspaceReliabilityPanel.test.tsx`、`routeEventPresentation.test.ts`，以及 `tests/e2e/workspace-harness.tsx`、`workspace-reliability.playwright.js` |

## 验证命令与结果

从仓库根目录运行。浏览器使用仓库现有 Vite 夹具，独立 Chromium 上下文和临时截图目录。沿用 11 月 13 日源码快照作差异比较，其 SHA-256 已核对为 `59bc2b9e2ea3f4a0c0ee3016af497cb7106c28f9a7dcc2793fd2d48be7457726`。

| 命令或流程 | 结果 |
| --- | --- |
| `pnpm test:unit --coverage` | 96 个测试文件，663 项通过 |
| `cargo test --manifest-path src-tauri/Cargo.toml --locked --all-targets` | 13 个测试目标，2296 项通过，3 项既有忽略（两项性能测试、一项真实公司网关探测） |
| `cargo clippy --manifest-path src-tauri/Cargo.toml --locked --all-targets -- -D warnings`、`cargo fmt --manifest-path src-tauri/Cargo.toml --check` | 通过 |
| `pnpm typecheck`、`pnpm format:check`、`pnpm build:renderer` | 通过。构建使用临时输出目录，Vite 仍提示主资源块超过 500 kB。 |
| `node --test scripts/check-trim-contract.test.mjs`、`node scripts/check-trim-contract.mjs` | 13 项合同测试通过，合同扫描通过 |
| `tests/e2e/*.playwright.js` | 7 个工作台浏览器流程通过，可靠性流程含 21 条显式断言。覆盖暗色、窄窗口、键盘与只读 IPC。 |

三种卡片状态的浏览器截图分别记录了[备用接管](../output/playwright/workspace-p1-fallback.png)、[主备全败](../output/playwright/workspace-p1-failure.png)和[退出延迟冷却](../output/playwright/workspace-p1-recovery.png)。

## 覆盖率

| 口径 | 新增及修改的可测行 | 整体可测行 |
| --- | ---: | ---: |
| TypeScript / TSX，Vitest V8 | 52 / 56，92.86% | 4264 / 7393，57.67%（V8 报告值） |
| Rust，LLVM 源码覆盖率 | 577 / 595，96.97% | 40345 / 54311，74.29% |

增量取 11 月 13 日源码快照与当前源码之间的新增及修改行，与 LCOV 可测行求交集。Rust 在项目包启用 `-C instrument-coverage`，运行 all-targets，再合并 13 个测试程序的覆盖数据；统计 `src-tauri/src` 内工具映射的代码，剔除测试文件及条件编译的测试项。前端整体沿用仓库 Vitest 配置。两端整体行覆盖率均低于 80%。

## 验收边界

本机 HTTP / TCP 验证了 Claude Code、Claude Desktop、Codex 和 Hermes 的代理转发路径。浏览器使用生产 React 组件和模拟 IPC。发送数记录代理交给传输层的尝试，测试上游另行核对收到的请求；已接受流式响应只表示开始响应。真实公司模型与四种原生客户端的联调仍待验收。
