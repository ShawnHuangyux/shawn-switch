// Real renderer with simulated Tauri IPC, including delayed and failed responses.
// prettier-ignore
async (page) => {
  const assert = (ok, detail) => { if (!ok) throw new Error(detail); };
  const button = name => page.getByRole("button", { name, exact: true });
  const count = command => page.evaluate(cmd =>
    window.__WORKSPACE_E2E__.calls.filter(c => c.command === cmd).length, command);
  await page.setViewportSize({ width: 1000, height: 650 });
  await page.goto("http://127.0.0.1:4317/tests/e2e/workspace-harness.html");
  await page.evaluate(() => {
    localStorage.removeItem("cc-switch-workspace-drafts-v1");
    localStorage.removeItem("cc-switch-workspace-run-selections");
  });
  await page.reload();
  await page.getByLabel("服务地址", { exact: true }).fill("https://fixture.invalid/v1");
  await button("保存连接").click();
  await button("编辑连接").waitFor();
  await page.getByLabel("Codex模型", { exact: true }).fill("company-model");
  await page.evaluate(() => {
    const f = window.__WORKSPACE_E2E__;
    f.failNextRunRead = true;
    f.gates.activationReply = new Promise(resolve => { f.deliver = resolve; });
  });
  await button("检查并应用").click();
  await button("立即查询").click();
  await button("打开客户端").waitFor();
  assert(await count("workspace_activate") === 1, "query never reapplies");
  assert(await count("workspace_run") === 2, "one failed poll and one explicit query");
  await page.evaluate(() => {
    const f = window.__WORKSPACE_E2E__;
    f.deliver();
    f.acceptRestart = true;
    f.failNextStatus = true;
  });
  await button("打开客户端").click();
  await page.getByText(/请勿重复启动/).waitFor();
  assert(await page.getByText(/启动请求已提交/).isVisible(), "keep submitted outcome");
  assert(await button("检查并应用").isDisabled(), "no actions until status confirmed");
  await button("重新读取状态").click();
  await button("打开客户端").waitFor();
  assert(await count("workspace_launch") === 1, "sync does not relaunch");
  await page.evaluate(() => { window.__WORKSPACE_E2E__.failNextWindowWrite = true; });
  await button("界面与系统偏好").click();
  const toggle = page.getByRole("checkbox", { name: /启动时静默/ });
  await toggle.click();
  await page.getByText(/保存失败/).waitFor();
  assert(!(await toggle.isChecked()), "failed save rolled back");
  await toggle.click();
  await page.getByText(/保存失败/).waitFor({ state: "hidden" });
  await button("完成").click();
  await button("界面与系统偏好").click();
  await toggle.waitFor();
  assert(await toggle.isChecked(), "retried preference survives reopen");
  assert(await count("set_window_preference") === 2, "two explicit writes");
  return { passed: true };
}
