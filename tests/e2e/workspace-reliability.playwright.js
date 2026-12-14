// Real Chromium + production React; all IPC evidence below is simulated.
// prettier-ignore
async (page) => {
  let assertions = 0;
  const assert = (value, message) => { if (!value) throw new Error(message); assertions++; };
  await page.setViewportSize({width:1000,height:650});
  await page.goto('http://127.0.0.1:4317/tests/e2e/workspace-harness.html');
  await page.evaluate(() => localStorage.removeItem('cc-switch-workspace-drafts-v1'));
  await page.reload();
  await page.getByLabel('连接名称', {exact:true}).fill('可靠性验收');
  await page.getByLabel('服务地址', {exact:true}).fill('https://fixture.invalid/v1');
  await page.getByLabel('访问密钥', {exact:true}).fill('fixture-only');
  await page.getByRole('button', {name:'保存连接',exact:true}).click();
  const row = page.getByRole('article', {name:'Codex客户端'});
  await row.getByLabel('Codex模型',{exact:true}).fill('primary');
  await row.getByRole('checkbox',{name:'启用模型降级'}).check();
  await row.getByRole('button',{name:'添加备用模型'}).click();
  await row.getByLabel('Codex备用模型',{exact:true}).fill('backup');
  await page.getByRole('button',{name:'检查并应用',exact:true}).click();
  await row.getByText('自动备用已开启',{exact:true}).waitFor();
  await row.getByText('暂无路由记录',{exact:true}).waitFor();
  assert(await row.getByText('已应用顺序：primary → backup').count() === 1,'applied order shown');
  await page.evaluate(() => {
    const base = {appId:'codex',connectionId:'fixture-connection',revision:1,providerId:'fixture-provider',fromModel:'primary',toModel:'backup',occurredAt:'2026-11-12T09:00:00Z',kind:'fallback',reason:'priority_route_unavailable',outcome:'response_started'};
    window.__WORKSPACE_E2E__.reliabilityRecords = [
      {...base,id:3,connectionId:'different',toModel:'WRONG-CONNECTION'},
      {...base,id:2,revision:2,toModel:'WRONG-REVISION'},
      {...base,id:1}
    ];
  });
  await row.getByRole('button',{name:'刷新路由记录'}).click();
  await row.getByText('最近响应来自备用模型：backup',{exact:true}).waitFor();
  await row.getByText('最近路由记录（1）',{exact:true}).click();
  assert(await row.getByText('优先路由不可用或暂缓，已选择备用模型',{exact:true}).count() === 1,'reason visible');
  assert(!(await row.innerText()).includes('WRONG-'),'connection/revision isolation');
  await row.getByRole('checkbox',{name:'启用模型降级'}).uncheck();
  await row.getByLabel('Codex模型',{exact:true}).fill('draft-only');
  assert(await row.getByText('自动备用已开启',{exact:true}).count() === 1,'draft does not alter applied protection');
  assert(await row.getByText('最近响应来自备用模型：backup',{exact:true}).count() === 1,'draft does not replace routing evidence');
  await page.evaluate(() => { window.__WORKSPACE_E2E__.failReliability=true; });
  await row.getByRole('button',{name:'刷新路由记录'}).click();
  await row.getByText('路由记录读取失败；下方为上次读取结果',{exact:true}).waitFor();
  assert(await row.getByText('最近响应来自备用模型：backup',{exact:true}).count() === 1,'read failure preserves marked stale evidence');
  await page.evaluate(() => {
    window.__WORKSPACE_E2E__.failReliability=false;
    const previous=window.__WORKSPACE_E2E__.reliabilityRecords.find(r=>r.id===1);
    window.__WORKSPACE_E2E__.reliabilityRecords=[{...previous,id:4,toModel:'primary',kind:'primary',reason:'primary_response',occurredAt:'2026-11-12T09:01:00Z'},previous];
  });
  await row.getByRole('button',{name:'刷新路由记录'}).click();
  await row.getByText('最近响应来自主模型：primary',{exact:true}).waitFor();
  assert(!(await row.innerText()).includes('路由记录读取失败'),'successful refresh clears error');
  assert(!(await row.innerText()).includes('已恢复正常'),'primary response is not global health claim');
  await page.evaluate(() => window.__WORKSPACE_E2E__.remount());
  await row.getByText('最近响应来自主模型：primary',{exact:true}).waitFor();
  await row.getByText('最近路由记录（2）',{exact:true}).click();
  assert(await row.getByText('primary → backup',{exact:true}).count() === 1,'remount reloads retained backend history');
  await page.evaluate(()=>document.documentElement.classList.add('dark'));
  await row.getByRole('region',{name:'自动备用与路由记录'}).screenshot({path:'output/playwright/workspace-reliability-dark.png'});
  await page.setViewportSize({width:540,height:720});
  assert(await page.evaluate(()=>document.documentElement.scrollWidth<=innerWidth),'narrow layout has no horizontal overflow');
  await row.getByRole('region',{name:'自动备用与路由记录'}).screenshot({path:'output/playwright/workspace-reliability-narrow.png'});
  const region = row.getByRole('region', {name:'自动备用与路由记录'});
  const refresh = () => row.getByRole('button',{name:'刷新路由记录'}).click();
  const before = await page.evaluate(() => window.__WORKSPACE_E2E__.calls.length);
  const externalRequests = [];
  page.on('request', req => { if (new URL(req.url()).hostname !== '127.0.0.1') externalRequests.push(req.url()); });
  await page.evaluate(() => {
    const fixture = window.__WORKSPACE_E2E__;
    fixture.reliabilityEvents = {appId:'codex', connectionId:'fixture-connection', revision:1,
      operationId:fixture.calls.find(c=>c.command==='workspace_activate').args.operationId,
      events:[{type:'request', id:5, requestId:1, occurredAt:'2026-11-12T09:02:00Z',
        result:'fallback_response',primaryModel:'primary',responseModel:'backup',cause:'cooldown',
        lastFailure:null,stop:null,sent:1,skipped:1,omitted:0,allCandidatesFailed:false,
        steps:[{model:'primary',tier:0,disposition:'skipped',cause:'cooldown'},
          {model:'backup',tier:1,disposition:'response_started',cause:null}]}]};
  });
  await refresh();
  await region.getByText('最近请求由备用模型 backup 响应',{exact:true}).waitFor();
  const details = region.getByText('查看路由详情',{exact:true});
  await details.focus();
  await details.press('Enter');
  await region.getByText('主模型 · 本次跳过 primary：路由处于冷却',{exact:true}).waitFor();
  assert(await region.getByText('已发送 1 次，跳过 1 次',{exact:true}).isVisible(),'cooldown skip is not a sent attempt');
  await region.screenshot({path:'output/playwright/workspace-p1-fallback.png'});
  await details.press('Enter');
  await page.evaluate(() => {
    const snapshot=window.__WORKSPACE_E2E__.reliabilityEvents;
    snapshot.events=[{...snapshot.events[0],id:6,requestId:2,occurredAt:'2026-11-12T09:03:00Z',
      result:'no_response',responseModel:null,cause:'timeout',lastFailure:'model_rejected',
      sent:2,skipped:0,stop:'exhausted',allCandidatesFailed:true,
      steps:[{model:'primary',tier:0,disposition:'failed',cause:'timeout'},
        {model:'backup',tier:1,disposition:'failed',cause:'model_rejected'}]}, ...snapshot.events];
  });
  await refresh();
  await region.getByText('最近请求未取得响应',{exact:true}).waitFor();
  assert(await region.getByText(/主备均已尝试并失败/).isVisible(),'failed request supersedes the last accepted fallback');
  await region.screenshot({path:'output/playwright/workspace-p1-failure.png'});
  await region.getByRole('button',{name:'查看模型配置'}).click();
  assert(await row.getByLabel('Codex模型',{exact:true}).evaluate(el=>document.activeElement===el),'edit focuses the matching client without a write');
  await page.evaluate(() => {
    const snapshot=window.__WORKSPACE_E2E__.reliabilityEvents;
    snapshot.events=[{type:'transition', id:7,occurredAt:'2026-11-12T09:04:00Z',model:'primary',
      profile:'streaming_reasoning',change:'priority_restored',cause:null}, {...snapshot.events[0],
      allCandidatesFailed:false,stop:'budget',lastFailure:'timeout',sent:1,steps:[snapshot.events[0].steps[0]]},...snapshot.events.slice(1)];
  });
  await refresh();
  await region.getByText(/primary（流式推理路由）已退出延迟冷却/).waitFor();
  assert(await region.getByText('最近请求未取得响应',{exact:true}).isVisible(),'transition preserves latest request');
  assert(await region.getByText(/已到达请求时间预算/).isVisible(),'partial attempt has its own budget summary');
  await region.screenshot({path:'output/playwright/workspace-p1-recovery.png'});
  await region.getByRole('button',{name:'打开诊断'}).click();
  await page.getByRole('dialog',{name:'工作台诊断信息'}).waitFor();
  assert(externalRequests.length===0,'inspection never sends an external HTTP request');
  const calls=await page.evaluate(()=>window.__WORKSPACE_E2E__.calls);
  assert(calls.slice(before).every(c=>['workspace_reliability','workspace_diagnostics'].includes(c.command)),'only observation IPC and read-only diagnostics');
  assert(calls.filter(c=>c.command==='workspace_activate').length===1,'observability never reapplies configuration');
  assert(calls.filter(c=>c.command==='workspace_reliability').every(c=>c.args.appId==='codex'&&c.args.connectionId==='fixture-connection'&&c.args.appliedRevision===1),'reads only applied scope');
  assert(calls.filter(c=>c.command==='workspace_reliability').every(c=>c.args.expectedOperationId===calls.find(c=>c.command==='workspace_activate').args.operationId),'reads require the applied operation identity');
  assert(calls.filter(c=>c.command==='workspace_launch').length===0,'observability never launches clients');
  return {result:'PASS',assertions,scope:'real Chromium + production React + simulated IPC; no real model/client'};
}
