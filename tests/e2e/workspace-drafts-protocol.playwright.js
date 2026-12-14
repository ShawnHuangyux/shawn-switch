// UI simulation only. Run via Playwright MCP browser_run_code_unsafe.
// prettier-ignore
async (page) => {
  const assert = (value, message) => { if (!value) throw new Error(message); };
  await page.goto('http://127.0.0.1:4317/tests/e2e/workspace-harness.html');
  await page.evaluate(() => localStorage.removeItem('cc-switch-workspace-drafts-v1'));
  await page.reload();
  await page.getByLabel('连接名称', { exact: true }).fill('Draft A');
  await page.getByLabel('服务地址', { exact: true }).fill('https://a.invalid/v1');
  await page.getByLabel('协议', { exact: true }).selectOption('responses');
  await page.getByText('对应接口：/responses', { exact: true }).waitFor();
  await page.getByRole('button', { name: '保存连接', exact: true }).click();
  await page.getByText('可选模型：2 个；也可手动输入。').waitFor();
  await page.getByLabel('Codex模型', { exact: true }).fill('draft-a');
  await page.getByRole('button', { name: '新建连接', exact: true }).click();
  await page.getByLabel('连接名称', { exact: true }).fill('Draft B');
  await page.getByLabel('服务地址', { exact: true }).fill('https://b.invalid/v1');
  await page.getByLabel('协议', { exact: true }).selectOption('chat');
  await page.getByRole('button', { name: '保存连接', exact: true }).click();
  await page.getByText('已选连接：Draft B · 修订 1').waitFor();
  assert(await page.getByLabel('Codex模型', { exact: true }).inputValue() === '', 'no A draft copied to B');
  await page.getByLabel('Codex模型', { exact: true }).fill('draft-b');
  await page.getByText('其他连接（1）', { exact: true }).click();
  await page.getByRole('button', { name: 'Draft A', exact: true }).click();
  await page.waitForFunction(() => document.querySelector('[aria-label="Codex模型"]').value === 'draft-a');
  await page.getByRole('button', { name: 'Draft B', exact: true }).click();
  await page.waitForFunction(() => JSON.parse(localStorage.getItem('cc-switch-workspace-drafts-v1')).selectedId === 'fixture-connection-2');
  await page.evaluate(() => window.__WORKSPACE_E2E__.remount());
  await page.getByText('已选连接：Draft B · 修订 1').waitFor();
  await page.waitForFunction(() => document.querySelector('[aria-label="Codex模型"]').value === 'draft-b');
  await page.evaluate(() => { window.__WORKSPACE_E2E__.failNextValidation = true; });
  await page.getByRole('button', { name: '仅验证', exact: true }).click();
  await page.getByText(/请核对网关文档：当前为 Chat Completions/).waitFor();
  await page.getByText('其他连接（1）', { exact: true }).click();
  await page.getByRole('button', { name: 'Draft A', exact: true }).click();
  assert(await page.getByText(/请核对网关文档：当前为 Chat Completions/).count() === 0, 'old hint removed');
  const calls = await page.evaluate(() => window.__WORKSPACE_E2E__.calls);
  assert(!calls.some(c => c.command === 'workspace_activate' || c.command === 'workspace_launch'), 'restoration never applies or launches');
  assert(calls.filter(c => c.command === 'workspace_save_connection').map(c => c.args.draft.protocol).join(',') === 'responses,chat', 'selected protocols saved');
  return { passed: true, checks: 'isolated A/B drafts, last selection on remount, protocol save and failure guidance', boundary: 'real browser, mock IPC' };
}
