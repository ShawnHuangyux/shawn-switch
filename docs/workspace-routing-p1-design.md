# P1 开发交接：解释模型降级、失败与恢复

状态：待实现的设计。首个交付物是已有客户端卡片中一条可以信任的「最近请求」摘要，以及可展开的原因和处理建议。以下路径均相对于仓库根目录。

## 开工基线

使用包含公司工作台和模型观测的当前工作区。当前 main 提交没有收全这些文件。异机接手时，可用 release/macos-review-evidence-20261113/source-snapshot.tar.gz 作为构建输入基线，配合本方案和 release/macos-build-manifest-2026-11-13.json；核对清单，不覆盖开发者已有改动。快照 SHA-256 为 59bc2b9e2ea3f4a0c0ee3016af497cb7106c28f9a7dcc2793fd2d48be7457726。11 月 13 日验收详见 docs/code-review-macos-2026-11-13.md，Hermes Chat 转换已修复。

现有语义：forwarder 接受上游响应后在 finalize_success 写入记录。前端区分备用策略草稿与已应用策略，可按绑定查看主备顺序和响应历史。记录为进程内有界队列，当前最多 100 条。此版沿用路由策略、重试预算、用户触发配置变更的流程和内存留存范围。首页重排、数据库迁移、完整会话回放放在其他版本。

## 交互合同：这次请求怎样了，我该做什么

| 真实情况 | 卡片摘要示例 | 展开后 / 用户动作 |
| --- | --- | --- |
| A 响应等候超时，B 已开始响应 | 最近请求由备用模型 B 响应 | 展示 A → B、时间和超时原因；用户可继续工作 |
| A 已处于冷却，本次直接用 B | 最近请求由备用模型 B 响应 | 写「本次跳过 A，路由处于冷却」；不要把历史超时算作本次尝试 |
| 最近请求失败，上一条记录是 B 成功 | 最近请求未取得响应 | 保留上一次响应作历史；仅在证据齐全时写「主备均已尝试并失败」。预算用尽、全部暂缓和提前终止单独表达 |
| 第一次恢复探测收到 A 响应 | 最近请求由主模型 A 响应 | 显示该路由的探测进展；继续沿用现有恢复判据 |
| 对应主路由真正退出延迟冷却 | 该主路由已恢复优先级 · 时间 | 作为最近状态变化单列；保持最近请求摘要，仅就这条路由陈述 |
| 客户端取消、绑定待确认、读取失败、无记录 | 分别保留取消/待确认/上次读取/暂无记录的语义 | 取消不触发故障提示；读取失败保留同一绑定的旧数据并标明。切换绑定立即清除旧展示 |

正常时默认只展开一行。失败时在当前客户端卡片内说明直接原因并给**一个可执行的下一步**：临时冷却提示稍后在原客户端重试，绑定内模型配置问题可定位该客户端的编辑区，其他或未知原因可打开已有诊断。查看原因、刷新、定位编辑及打开诊断都不得发送模型请求、提交配置、重启客户端。“仅重试失败项”目前处理配置应用，不能用它重放用户请求。第一版沿用现有刷新并复用已有降级通知，不每次尝试都弹窗。

## 代码改动与数据契约

### 1. 为一次转发保留有界决策证据

在 src-tauri/src/proxy/forwarder.rs 的 forward_with_retry 边界创建一次请求专用的轻量 collector，传入 forward_with_retry_inner。以代理本地序号关联尝试，不使用客户端 session ID。一次逻辑请求只产生一个请求结果，普通转发和整流器重试共用 collector；取消或 neutral 路径单独处理。中间失败只进该次摘要。最终 Ok/Err 汇合处负责完成记录，避免在每个提前 return 分别写入。可保留 finalize_success 提供最终出站模型等事实，但指定唯一结果写入者，不能让新旧记录器双计。流式响应以现有 accepted/response_started 为边界，接收后的断流不回溯改写成首次路由失败。

- 在实际发送和许可拒绝处区分「已发请求」和「跳过」。模型熔断用 ModelCircuitOpen；延迟准入由 model_latency 的 acquire 返回具体拒绝原因（冷却中或已有试探占用）。网络超时、总预算截止和客户端取消需用发生点的类型化证据。不解析错误字符串猜测首包超时、鉴权失败或模型不可用。
- 在 model_fallback.rs 的 RouteAttemptPlanner 保留只读停止原因，覆盖时间预算、尝试数、扫描/深度限制、正常候选耗尽、请求级停止。保持 next_attempt 顺序、预算扣减和回退行为一致。仅在实际存在备用、所有可归属的配置候选均有已发送且失败证据、没有跳过/截断时展示「主备均尝试失败」。无法证明覆盖全部时展示「本次未取得响应」及已知原因。
- 对多级备用和跨 provider 扫描，保留模型档位、原因与尝试的对应关系。主档位离开的原因和最后一个失败原因分别保存；若同档多个原因不一致，用「多个优先路由不可用」并列出可归属细节。provider-only 切换不算模型降级。工作台只接收能证明属于当前绑定的证据，不能通过最后一个错误、前端下拉选中项或模型同名推断归属。无法归属时省略。
- 数据白名单只含工作台内部标识、已知模型标识、类型化原因、时间、有限计数。不得写入上游错误正文、请求、提示词、认证头、完整 URL 或内部路由 key。不要保存 ProxyError.to_string()。限制摘要每个请求的明细数（建议 8 条，超出记录省略数）；保留总尝试/跳过计数。观测失败不改变代理返回值；锁内不执行 I/O。

定位参考（行号以 11 月 13 日快照为准）：forwarder.rs:887 为逐候选循环，:913 是 provider 准入跳过，:992 是模型熔断或延迟暂缓，:1537 起分类实际失败。:1624 和 :1664 为主要终止出口；整流器还有多个提前返回。:1834 附近将未发送与总预算耗尽判为 Neutral，观测应继承这个判定。model_fallback.rs:441 的 next_attempt 目前以同一 None 表达多种停止条件，新增停止原因应来自具体分支。

### 2. 让状态机发布它实际发生的变化

在 src-tauri/src/proxy/model_latency.rs 从 permit.finish/complete 的既有 generation 校验及状态更新处产出小型 transition 值，在释放锁后交给观测层。可暴露进入冷却（超时或持续慢）、恢复探测进展、退出延迟冷却。无变化、旧 generation 的迟到完成以及 Drop 释放不能发出“已恢复”。复用现有时钟、阈值和请求驱动探测；不额外发探活。模型断路器和延迟冷却有独立状态。若只有延迟门控证据，文案应限定为“该主路由已退出延迟冷却”；只有获得相应门控证据才使用更强的恢复措辞。

同一 app/provider/model 的流式、非流式、推理等分组可有独立状态。向 UI 提供安全的分组标记及事件时间（如“流式推理路由”），不公开内部 key。恢复是该路由的历史事件；单个历史事件不得被渲染为整个客户端的实时健康灯。若希望展示实时剩余冷却时间，需另有当前状态快照，第一版无需实现。

### 3. 扩展只读 IPC，保持旧记录语义

复用 model_observations.rs、services/workspace.rs::reliability、commands/workspace.rs 和 src/lib/api/workspace.ts。保留 workspace_reliability 的 appId、connectionId、appliedRevision、expectedOperationId 和当前 provider 代际检查。建议并行返回下列两种投影，由同一有界事件源生成；不要把失败伪装成带空 toModel 的 ModelObservation。

~~~ts
// records 继续仅含旧版主/备用已接受响应；events 按后端记录序号倒序。
// 以下为建议新增的契约，字段名可按既有序列化规范微调。
type ReliabilityV2 = { records: ModelObservation[]; events?: RouteEvent[] };
type RouteEvent = { id: number; occurredAt: string } & (
  | { type: "request"; requestId: number; primaryModel: string | null;
      result: "primary_response" | "fallback_response" | "no_response" | "cancelled";
      responseModel: string | null; cause: Cause | null; stop: Stop | null;
      sent: number; skipped: number; steps: Step[]; omitted: number }
  | { type: "transition"; model: string; profile: string;
      change: "cooling_started" | "probe_progress" | "priority_restored"; // 此处恢复仅限该路由画像的延迟门控
      cause: Cause | null }
);
type Step = { model: string | null; disposition: "failed" | "skipped" | "response_started"; cause: Cause | null };
type Cause = "timeout" | "sustained_slow" | "cooldown" | "probe_in_flight" |
  "circuit_open" | "model_rejected" | "provider_unavailable" | "unknown";
type Stop = "exhausted" | "budget" | "attempt_cap" | "scan_limit" | "depth_limit" |
  "all_deferred" | "request_stopped" | "unknown";
~~~

旧调用方继续读取 records；新 UI 连接旧后端遇到缺失 events 时回退到现有文案。来源不明的原因回退通用提示。事件序号在入队时分配，用来表达最终观测顺序；requestId 不表示完成顺序。UI 分别选最新请求和最新相关状态变化，不拿 events[0] 同时代表两者。保留按应用、连接、修订、实际 provider 和操作代际隔离，且不会用空作用域取全局记录。并发、切换绑定与旧 IPC 响应晚到均要验证。

### 4. 展示和动作

在 src/components/workspace/WorkspaceReliability.tsx 接入新字段；将纯文案和动作映射放在独立的展示模块。优先复用已有工作台控制，BusinessWorkspace.tsx 只传必要的定位编辑/打开诊断回调。主区展示已应用策略、最新请求摘要和必要时的一项动作；详细时间线按需展开。切换模型草稿不改变事实区。失败用文字及图标提示，详情可键盘操作；保留暗色、窄窗口及刷新错误回退。

## 分阶段提交与验收

1. **先写红测，建立证据契约。** 在现有 planner、延迟状态机、观测存储测试中锁定语义；增加旧 IPC 载荷兼容用例。单次响应和恢复事件若被混同，测试必须失败。
2. **接入 Rust 路由后跑本机 HTTP 集成。** 使用已有 model_latency_forward_tests.rs 与 tests/proxy_model_fallback.rs 的测试服务器，核对上游实收请求序列、响应结果和观测事件三者一致，再挂前端。复测原有 Claude Code、Codex、Claude Desktop、Hermes 路由。
3. **接入卡片，跑浏览器回归。** 扩展 tests/e2e/workspace-reliability.playwright.js 及夹具；运行已有工作台流程。观察级操作不得产生 activate/validate/launch 或额外模型流量。分别保存一个备用成功、一个主备失败、一个恢复事件的截图或断言证据。
4. **交付证据。** 给出修改文件、测试命令和结果，以及“本机 HTTP / 浏览器模拟 IPC / 原生实机”分别验证了哪些环节。以 11 月 13 日有效基线复测全量前端和 Rust all-targets、格式、类型、Clippy 和合同检查。新增与修改逻辑报告覆盖率，目标 80% 以上，全仓结果单列。需要真实端到端验收时，使用获授权的测试连接及客户端；缺少条件的项目标记待验收。

| 必测回归 | 关键断言 |
| --- | --- |
| A 超时 → B 响应；A 处于冷却 → B 响应 | 两次原因不同；第二次实际未发 A；每次逻辑请求只有一个结果，原有降级通知不重复 |
| A、B 都真实调用失败；预算耗尽只调用 A；A、B 都被跳过 | 三种停止原因和发送计数正确；只有第一种显示“主备均尝试失败” |
| 同模型换 provider；显式请求其他模型；跨绑定扫描 | 不误报备用模型，不给无关绑定显示原因或模型记录 |
| 第一次快速探测、第二次达标探测、过期探测晚到、不同 profile 同时工作 | 首次仅标进展，状态机实际恢复才出现恢复事件；迟到及其他 profile 不改写本路由状态 |
| 中途取消；整流器重试成功/失败；流式收到响应后断流 | 不错报主备耗尽或完整任务成功；保留已有取消、预算和重试语义 |
| 上一次 B 响应，本次主备全败；绑定同 revision 重新应用；缓存过期、队列上限、旧后端 | 新失败可见，旧成功仍可作历史；无跨代记录、未确认时不显示健康；有界队列与旧界面语义正确 |
| 安全与开销 | 假密钥、带查询串地址、上游错误正文未进入 IPC；观测写失败不改变原请求结果；读取记录不触发探测、重试、应用配置或启动 |

开发完成的判断标准：在同一个客户端上，经本机 HTTP 验证真实经历主模型超时、备用接管、恢复探测及主备全部失败，再用浏览器验证这些不同结果在卡片上可分辨、有时间、有处理建议。提交说明中单列未验证的原生客户端路径。
