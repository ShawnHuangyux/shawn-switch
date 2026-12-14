// Execute with Playwright MCP browser_run_code_unsafe({ filename: absolutePath }).
// Renderer-only simulation: no real client, credentials, or model requests.
// prettier-ignore
async (page) => {
  const assert = (condition, message) => { if (!condition) throw new Error(message); };
  await page.goto('http://127.0.0.1:4317/tests/e2e/workspace-harness.html');
  await page.evaluate(() => localStorage.removeItem("cc-switch-workspace-drafts-v1"));
  await page.reload();
  await page.getByLabel('服务地址', { exact: true }).fill('https://fixture.invalid/v1');
  await page.getByLabel('访问密钥', { exact: true }).fill('fixture-key');
  await page.getByRole('button', { name: '保存连接', exact: true }).click();
  await page.getByText('可选模型：2 个；也可手动输入。').waitFor();
  await page.getByLabel('Codex模型', { exact: true }).fill('company-model');
  const row = page.getByRole('article', { name: 'Codex客户端', exact: true });
  await row.getByRole('checkbox', { name: '启用模型降级' }).check();
  await row.getByRole('button', { name: '添加备用模型' }).click();
  await page.getByLabel('Codex备用模型', { exact: true }).fill('reasoning-model');
  for (const entry of ['编辑连接', '新建连接']) {
    await page.getByRole('button', { name: entry, exact: true }).click();
    assert(await page.getByRole('button', { name: '检查并应用' }).isDisabled(), 'editor must block apply');
    await page.getByRole('button', { name: '取消', exact: true }).click();
    assert(await page.getByLabel('Codex模型', { exact: true }).inputValue() === 'company-model', 'main model preserved');
    assert(await page.getByLabel('Codex备用模型', { exact: true }).inputValue() === 'reasoning-model', 'backup preserved');
    await page.getByText('可选模型：2 个；也可手动输入。').waitFor();
  }
  await page.getByRole('button', { name: '编辑连接', exact: true }).click();
  await page.getByRole('button', { name: '保存连接', exact: true }).click();
  await page.getByLabel('服务地址', { exact: true }).waitFor({ state: 'detached' });
  assert(await page.getByLabel('Codex模型', { exact: true }).inputValue() === 'company-model', 'main model preserved');
  await page.getByRole('button', { name: '检查并应用' }).click();
  await page.getByText('配置已应用；请按需手动打开客户端。').waitFor();
  const calls = await page.evaluate(() => window.__WORKSPACE_E2E__.calls);
  const applied = calls.filter(call => call.command === 'workspace_activate');
  assert(applied.length === 1, 'exactly one activation');
  assert(JSON.stringify(applied[0].args.selections) === JSON.stringify([{
    appId: 'codex', modelId: 'company-model',
    modelFallbackPolicy: { enabled: true, chains: [{
      primaryModel: 'company-model', fallbackModels: ['reasoning-model'],
    }] },
  }]), 'actual applied selection matches retained model and backup');
  return { passed: true, scenarios: ['cancel edit', 'cancel new', 'save same connection', 'apply retained models'], boundary: 'real browser, mock IPC only' };
}
