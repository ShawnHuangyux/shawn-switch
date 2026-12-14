// Renderer-only acceptance. Execute with Playwright MCP browser_run_code_unsafe.
// prettier-ignore
async (page) => {
  const output = "release/hermes-workspace-evidence-20261106";
  let assertions = 0;
  const assert = (condition, message) => {
    if (!condition) throw new Error(message);
    assertions += 1;
  };
  await page.setViewportSize({ width: 1280, height: 960 });
  await page.goto("http://127.0.0.1:4317/tests/e2e/workspace-harness.html?hermes");
  await page.evaluate(() => localStorage.removeItem("cc-switch-workspace-drafts-v1"));
  await page.reload();
  await page.getByLabel("连接名称", { exact: true }).fill("Hermes 降级验收连接");
  await page
    .getByLabel("服务地址", { exact: true })
    .fill("https://fixture.invalid/v1");
  await page.getByLabel("访问密钥", { exact: true }).fill("fixture-only");
  await page.getByRole("button", { name: "保存连接", exact: true }).click();
  await page
    .getByText("可选模型：2 个；也可手动输入。", { exact: true })
    .waitFor();
  const row = page.getByRole("article", { name: "Hermes客户端" });
  await row.getByLabel("Hermes模型", { exact: true }).fill("primary");
  await row.getByRole("checkbox", { name: "启用模型降级" }).check();
  for (const [index, model] of ["backup-1", "backup-2"].entries()) {
    await row.getByRole("button", { name: "添加备用模型" }).click();
    await row
      .getByLabel("Hermes备用模型", { exact: true })
      .nth(index)
      .fill(model);
  }
  await page
    .getByRole("button", { name: "检查并应用", exact: true })
    .click();
  await page
    .getByText("UI mock 应用完成；未写入真实客户端", { exact: true })
    .waitFor();
  const calls = await page.evaluate(() => window.__WORKSPACE_E2E__.calls);
  const activation = calls.find(
    (call) => call.command === "workspace_activate",
  );
  const expected = {
    enabled: true,
    chains: [
      { primaryModel: "primary", fallbackModels: ["backup-1", "backup-2"] },
    ],
  };
  assert(
    JSON.stringify(activation.args.selections[0].modelFallbackPolicy) ===
      JSON.stringify(expected),
    "IPC must preserve the ordered model fallback chain",
  );
  assert(
    await row.getByRole("checkbox", { name: "启用模型降级" }).isChecked(),
    "status refresh must keep fallback enabled",
  );
  const backups = row.getByLabel("Hermes备用模型", { exact: true });
  assert(
    (await backups.count()) === 2,
    "status refresh must preserve both backups",
  );
  assert(
    (await backups.nth(0).inputValue()) === "backup-1",
    "first backup order",
  );
  assert(
    (await backups.nth(1).inputValue()) === "backup-2",
    "second backup order",
  );
  await row.getByRole("button", { name: "打开新会话 Hermes" }).click();
  const launch = await page.evaluate(() => window.__WORKSPACE_E2E__.calls.find(call => call.command === "workspace_launch"));
  assert(launch.args.appId === "hermes" && launch.args.restart === true, "Hermes opens a new session through its own IPC binding");
  await page.screenshot({
    path: `${output}/05-fallback-enabled.png`,
    fullPage: true,
  });
  await row.getByRole("checkbox", { name: "启用模型降级" }).uncheck();
  await page
    .getByRole("button", { name: "检查并应用", exact: true })
    .click();
  await page.waitForFunction(
    () =>
      window.__WORKSPACE_E2E__.calls.filter(
        (call) => call.command === "workspace_activate",
      ).length === 2,
  );
  const disabled = await page.evaluate(
    () =>
      window.__WORKSPACE_E2E__.calls.filter(
        (call) => call.command === "workspace_activate",
      )[1].args.selections[0],
  );
  assert(
    !disabled.modelFallbackPolicy || !disabled.modelFallbackPolicy.enabled,
    "disabling must remove the effective fallback policy",
  );
  const applyButton = page.getByRole("button", {
    name: "检查并应用",
    exact: true,
  });
  await applyButton.waitFor();
  assert(
    await applyButton.isEnabled(),
    "disabled policy application must finish and release UI",
  );
  await page.screenshot({
    path: `${output}/06-fallback-disabled.png`,
    fullPage: true,
  });
  return {
    result: "PASS",
    assertions,
    scope: "real React renderer + mock IPC; no real client/model requests",
    calls: await page.evaluate(() => window.__WORKSPACE_E2E__.calls),
  };
}
