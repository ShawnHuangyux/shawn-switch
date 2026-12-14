// Execute with Playwright MCP browser_run_code_unsafe({ filename: absolutePath }).
// This is a renderer simulation. It never invokes a real Tauri backend/client.
// prettier-ignore
async (page) => {
  const output = "release/workspace-flow-evidence-20261106";
  let assertions = 0;
  const assert = (condition, message) => {
    if (!condition) throw new Error(message);
    assertions += 1;
  };
  const waitText = async (text) =>
    page.getByText(text, { exact: true }).waitFor();
  const calls = () => page.evaluate(() => window.__WORKSPACE_E2E__.calls);
  await page.setViewportSize({ width: 1000, height: 650 });
  await page.goto("http://127.0.0.1:4317/tests/e2e/workspace-harness.html");
  await page.evaluate(() => localStorage.removeItem("cc-switch-workspace-drafts-v1"));
  await page.reload();
  await waitText("还没有连接。新建后即可绑定客户端。");
  assert(
    await page.getByRole("button", { name: "仅验证" }).isDisabled(),
    "validation blocked until save",
  );
  await page.getByLabel("连接名称", { exact: true }).fill("浏览器模拟连接");
  await page
    .getByLabel("服务地址", { exact: true })
    .fill("https://fixture-gateway.invalid/v1");
  await page
    .getByLabel("访问密钥", { exact: true })
    .fill("fixture-only-not-a-secret");
  await page.getByLabel("协议", { exact: true }).selectOption("responses");
  await page.getByRole("button", { name: "保存连接", exact: true }).click();
  await waitText("可选模型：2 个；也可手动输入。");
  let audit = await calls();
  const saved = audit.find(
    (call) => call.command === "workspace_save_connection",
  );
  assert(
    JSON.stringify(saved.args) ===
      JSON.stringify({
        draft: {
          name: "浏览器模拟连接",
          baseUrl: "https://fixture-gateway.invalid/v1",
          apiKey: "fixture-only-not-a-secret",
          protocol: "responses",
        },
        expectedRevision: null,
      }),
    "saved draft and revision IPC",
  );
  assert(
    await page.getByLabel("Codex", { exact: true }).isChecked(),
    "only installed Codex selected",
  );
  assert(
    !(await page.getByLabel("Claude Code", { exact: true }).isChecked()),
    "missing CLI not selected",
  );
  await page.getByRole("button", { name: "刷新模型列表", exact: true }).click();
  await page.waitForFunction(
    () =>
      window.__WORKSPACE_E2E__.calls.filter(
        (call) => call.command === "workspace_models",
      ).length === 2,
  );
  await waitText("可选模型：2 个；也可手动输入。");
  await page.getByLabel("Codex模型", { exact: true }).fill("company-model");
  await page.evaluate(() => {
    window.__WORKSPACE_E2E__.failNextValidation = true;
    window.__WORKSPACE_E2E__.holdValidation = true;
  });
  await page.getByRole("button", { name: "仅验证", exact: true }).click();
  assert(
    await page
      .getByRole("button", { name: "编辑连接", exact: true })
      .isDisabled(),
    "connection edit locked during validation",
  );
  await page.evaluate(() => {
    window.__WORKSPACE_E2E__.holdValidation = false;
    window.__WORKSPACE_E2E__.releaseValidation();
  });
  await page
    .getByRole("alert")
    .filter({ hasText: "UI_FIXTURE_TIMEOUT" })
    .waitFor();
  assert(
    !(await page
      .getByText("正在按客户端发送有限验证请求…", { exact: true })
      .count()),
    "error clears running feedback",
  );
  await page.screenshot({
    path: `${output}/01-validation-error.png`,
    fullPage: true,
    animations: "disabled",
  });
  await page.getByRole("button", { name: "仅验证", exact: true }).click();
  await waitText("验证通过，可应用配置。");
  await page.evaluate(() => {
    window.__WORKSPACE_E2E__.failNextStatus = true;
    window.__WORKSPACE_E2E__.standardMode = true;
  });
  await page
    .getByRole("button", { name: "检查并应用", exact: true })
    .click();
  await page
    .getByRole("alert")
    .filter({
      hasText: "配置已提交；状态同步失败：UI_FIXTURE_STATUS_UNAVAILABLE",
    })
    .waitFor();
  assert(
    await page
      .getByRole("button", { name: "检查并应用", exact: true })
      .isDisabled(),
    "status uncertainty blocks duplicate apply",
  );
  assert(
    await page
      .getByRole("button", { name: "打开 Codex", exact: true })
      .isDisabled(),
    "status uncertainty blocks stale launch",
  );
  assert(
    !(await page
      .getByText("配置已应用；请按需手动打开客户端。", { exact: true })
      .count()),
    "uncertainty clears applied feedback",
  );
  await page.screenshot({
    path: `${output}/04-status-read-failed.png`,
    fullPage: true,
    animations: "disabled",
  });
  await page.getByRole("button", { name: "重新读取状态", exact: true }).click();
  await page.getByRole("button", { name: "重启 Codex", exact: true }).waitFor();
  await page
    .getByText(
      "配置及文本路径通过；high 未通过验证（MODEL_UNAVAILABLE），已使用标准模式。真实客户端任务待执行",
      { exact: true },
    )
    .first()
    .waitFor();
  const open = page.getByRole("button", {
    name: "打开客户端",
    exact: true,
  });
  assert(
    await open.isEnabled(),
    "newly applied restart-required binding can open",
  );
  await page.screenshot({
    path: `${output}/02-applied-awaiting-open.png`,
    fullPage: true,
    animations: "disabled",
  });
  assert(!(await calls()).some(c => c.command === "workspace_launch"), "never auto launch");
  await page.getByLabel("Codex模型", { exact: true }).fill("changed-model");
  assert(await page.getByRole("button", { name: "打开客户端", exact: true }).count() === 0, "draft change leaves launch step");
  await page.getByLabel("Codex模型", { exact: true }).fill("company-model");
  await open.click();
  await waitText("已取消打开，客户端保持原状。");
  assert(!(await calls()).some(c => c.command === "workspace_launch"), "declined restart never launches");
  await page.evaluate(() => { window.__WORKSPACE_E2E__.acceptRestart = true; });
  await open.click();
  await page
    .getByRole("status")
    .filter({ hasText: "未打开真实客户端" })
    .waitFor();
  await page.getByRole("button", { name: "打开 Codex", exact: true }).waitFor();
  audit = await calls();
  const validated = audit.filter(
    (call) => call.command === "workspace_validate",
  );
  const activated = audit.filter(
    (call) => call.command === "workspace_activate",
  );
  const launched = audit.filter((call) => call.command === "workspace_launch");
  assert(
    validated.length === 2,
    "one simulated failure and one retry, no front-end revalidation during apply",
  );
  for (const call of validated)
    assert(
      JSON.stringify(call.args) ===
        JSON.stringify({
          connectionId: "fixture-connection",
          revision: 1,
          selections: [{ appId: "codex", modelId: "company-model" }],
        }),
      "selected validation IPC",
    );
  assert(audit.filter(c => c.command === "plugin:dialog|ask").length === 2, "one prompt per desktop restart attempt");
  assert(activated.length === 1, "one activation");
  assert(
    activated[0].args.connectionId === "fixture-connection" &&
      activated[0].args.revision === 1 &&
      JSON.stringify(activated[0].args.selections) ===
        JSON.stringify([{ appId: "codex", modelId: "company-model" }]),
    "activation bound model and revision",
  );
  assert(
    /^workspace-0-/.test(activated[0].args.operationId),
    "durable operation ID",
  );
  assert(
    launched.length === 1 &&
      JSON.stringify(launched[0].args) ===
        JSON.stringify({ appId: "codex", workspace: null, restart: true }),
    "Codex restart launch IPC",
  );
  assert(!(await page.getByRole("alert").count()), "retry cleared error");
  await page.screenshot({
    path: `${output}/03-open-request-recorded.png`,
    fullPage: true,
    animations: "disabled",
  });
  return {
    result: "PASS",
    scope:
      "real renderer + mock Tauri IPC only; not Windows runtime or real model response",
    assertions,
    calls: audit,
  };
}
