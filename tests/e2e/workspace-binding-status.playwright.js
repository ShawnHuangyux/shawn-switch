// Execute with Playwright MCP browser_run_code_unsafe({ filename: absolutePath }).
// UI simulation only: no real client/model calls.
// prettier-ignore
async (page) => {
  const assert = (value, message) => { if (!value) throw new Error(message); };
  await page.setViewportSize({ width: 1000, height: 650 });
  await page.goto('http://127.0.0.1:4317/tests/e2e/workspace-harness.html');
  await page.evaluate(() => localStorage.removeItem("cc-switch-workspace-drafts-v1"));
  await page.reload();
  await page.getByLabel('连接名称', { exact: true }).fill('连接A');
  await page.getByLabel('服务地址', { exact: true }).fill('https://a.invalid/v1');
  await page.getByRole('button', { name: '保存连接', exact: true }).click();
  await page.getByText('可选模型：2 个；也可手动输入。').waitFor();
  await page.getByLabel('Codex模型', { exact: true }).fill('company-model');
  await page.getByRole('button', { name: '检查并应用' }).click();
  const row = page.getByRole('article', { name: 'Codex客户端', exact: true });
  await row.getByText('已应用配置：连接A · v1 · 主模型 company-model', { exact: true }).waitFor();
  const relevantCalls = () => page.evaluate(() => window.__WORKSPACE_E2E__.calls.filter(
    c => ['workspace_activate', 'plugin:dialog|ask', 'workspace_launch'].includes(c.command)
  ));
  const assertCommands = async (expected) => {
    const actual = (await relevantCalls()).map(c => c.command);
    assert(JSON.stringify(actual) === JSON.stringify(expected), 'unexpected calls: ' + JSON.stringify(actual));
  };
  const apply = 'workspace_activate', ask = 'plugin:dialog|ask', launch = 'workspace_launch';
  const model = page.getByLabel('Codex模型', { exact: true });
  await model.fill('intermediate-draft');
  await model.fill('reasoning-model');
  await assertCommands([apply]);
  await row.getByRole('button', { name: '重启 Codex', exact: true }).click();
  await row.getByText('已应用配置：连接A · v1 · 主模型 reasoning-model', { exact: true }).waitFor();
  await page.waitForFunction(() => window.__WORKSPACE_E2E__.calls.some(c => c.command === 'plugin:dialog|ask'));
  await assertCommands([apply, apply, ask]);
  const actions = await relevantCalls();
  assert(actions[1].args.selections.length === 1 && actions[1].args.selections[0].appId === 'codex' &&
    actions[1].args.selections[0].modelId === 'reasoning-model', 'apply only the final Codex draft');
  await page.evaluate(() => { window.__WORKSPACE_E2E__.acceptRestart = true; });
  await row.getByRole('checkbox', { name: '启用模型降级' }).check();
  await row.getByRole('button', { name: '添加备用模型' }).click();
  await row.getByRole('textbox', { name: 'Codex备用模型', exact: true }).fill('backup-model');
  await assertCommands([apply, apply, ask]);
  await row.getByRole('button', { name: '重启 Codex', exact: true }).click();
  await row.getByRole('button', { name: '打开 Codex', exact: true }).waitFor();
  await assertCommands([apply, apply, ask, apply, ask, launch]);
  const accepted = await relevantCalls();
  assert(accepted[3].args.selections[0].modelFallbackPolicy.chains[0].fallbackModels[0] === 'backup-model',
    'fallback-only edit was applied');
  assert(accepted[5].args.appId === 'codex' && accepted[5].args.restart === true, 'confirmed Codex restart');
  await page.evaluate(() => { window.__WORKSPACE_E2E__.codexRunning = false; });
  await model.fill('new-primary');
  await row.getByRole('button', { name: '打开 Codex', exact: true }).click();
  await row.getByText('已应用配置：连接A · v1 · 主模型 new-primary', { exact: true }).waitFor();
  await page.waitForFunction(() => window.__WORKSPACE_E2E__.calls.filter(c => c.command === 'workspace_launch').length === 2);
  await assertCommands([apply, apply, ask, apply, ask, launch, apply, launch]);
  const opened = (await relevantCalls()).at(-1);
  assert(opened.args.appId === 'codex' && opened.args.restart === false, 'closed Codex opens directly');
  return { passed: true, viewport: '1000x650', boundary: 'real browser, mock IPC' };
}
