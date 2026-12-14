// Real renderer, simulated IPC. Release each response explicitly to exercise races.
// prettier-ignore
async (page) => {
  const assert = (ok, description) => { if (!ok) throw new Error(description); };
  const button = (name) => page.getByRole("button", { name, exact: true });
  const field = (name) => page.getByLabel(name, { exact: true });
  const hold = (command) => page.evaluate((cmd) => {
    const fixture = window.__WORKSPACE_E2E__;
    fixture.release ??= {};
    fixture.gates[cmd] = new Promise(resolve => { fixture.release[cmd] = resolve; });
  }, command);
  const release = (command) => page.evaluate((cmd) => {
    window.__WORKSPACE_E2E__.release[cmd]();
  }, command);
  const calls = (command) => page.evaluate((cmd) =>
    window.__WORKSPACE_E2E__.calls.filter(c => c.command === cmd), command);
  await page.setViewportSize({ width: 1000, height: 650 });
  await page.goto("http://127.0.0.1:4317/tests/e2e/workspace-harness.html");
  await page.evaluate(() => {
    localStorage.removeItem("cc-switch-workspace-drafts-v1");
    localStorage.removeItem("cc-switch-workspace-run-selections");
  });
  await page.reload();
  await hold("workspace_save_connection");
  await field("连接名称").fill("网关 A");
  await field("服务地址").fill("https://a.invalid/v1");
  await button("保存连接").click();
  await button("保存中…").waitFor();
  for (const name of ["连接名称","服务地址","访问密钥","协议"])
    assert(await field(name).isDisabled(), name + " must be locked");
  await release("workspace_save_connection");
  await button("编辑连接").waitFor();
  await field("Codex模型").fill("company-model");
  await page.evaluate(() => { window.__WORKSPACE_E2E__.failNextApply = true; });
  await button("检查并应用").click();
  const retry = button("仅重试失败项");
  await retry.waitFor();
  await button("新建连接").click();
  await field("连接名称").fill("网关 B");
  await field("服务地址").fill("https://b.invalid/v1");
  await button("保存连接").click();
  await page.getByText("https://b.invalid/v1", { exact: true }).waitFor();
  assert(await retry.isDisabled(), "cannot retry A while viewing B");
  await page.getByText(/其他连接（/).click();
  await button("网关 A").click();
  await field("Codex模型").fill("changed-draft");
  await hold("workspace_activate");
  await hold("workspace_cancel");
  await retry.click();
  await button("取消操作").click();
  assert(await button("取消中…").isDisabled(), "pending cancellation is locked");
  const activated = await calls("workspace_activate");
  assert(activated.length === 2 && activated[0].args.connectionId === activated[1].args.connectionId &&
    activated[1].args.selections[0].modelId === "company-model", "retry uses A's original model");
  await release("workspace_activate");
  const done = page.getByText("配置已应用；请按需手动打开客户端。", { exact: true });
  await done.waitFor();
  await release("workspace_cancel");
  await page.evaluate(() => new Promise(resolve => requestAnimationFrame(() => requestAnimationFrame(resolve))));
  assert(await done.isVisible(), "late cancellation cannot replace success");
  assert((await calls("workspace_cancel")).length === 1, "only one cancel command");
  assert((await calls("workspace_launch")).length === 0, "never launch automatically");
  return { passed: true };
}
