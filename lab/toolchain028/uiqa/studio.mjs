import fs from 'node:fs';
import path from 'node:path';
import {setTimeout as sleep} from 'node:timers/promises';

const [profile, file, expectedPath, mode] = process.argv.slice(2);
const result = {
  scope: 'Copied release EXE, dedicated Windows desktop, fresh WebView2 profile',
  startedUTC: new Date().toISOString(), status: 'RUNNING', milestones: [], actions: [],
  mode, protocol: {}, layouts: [],
};
function save() {
  fs.writeFileSync(file, JSON.stringify(result, null, 2) + '\n');
}
function mark(step) {
  result.milestones.push(step);
  save();
}
function check(condition, key) {
  if (!condition) throw new Error(key);
}
async function until(label, fn, max = 30000) {
  const cutoff = Date.now() + max;
  while (Date.now() < cutoff) {
    const value = await fn();
    if (value) return value;
    await sleep(120);
  }
  throw new Error(label);
}
const positions = ['installed', 'running', 'connection', 'mcp', 'business'];
let socket;
let id = 0;
const requests = new Map();
async function connect() {
  const link = await until('PROFILE_PORT_NOT_READY', () => {
    for (const sub of ['EBWebView', '']) {
      const active = path.join(profile, sub, 'DevToolsActivePort');
      if (!fs.existsSync(active)) continue;
      const [port, browser] = fs.readFileSync(active, 'utf8').trim().split(/\r?\n/);
      if (/^\d+$/.test(port) && /^\/devtools\/browser\/[\da-f-]+$/i.test(browser))
        return { port, browser };
    }
  });
  const { port, browser } = link;
  const local = '127.0.0.1:' + port;
  const get = async name => {
    const response = await fetch('http://' + local + '/json/' + name,
      { redirect:'error', signal: AbortSignal.timeout(3000) });
    return response.json();
  };
  const ver = await get('version');
  check(new URL(ver.webSocketDebuggerUrl).pathname === browser,'PROFILE_MISMATCH');
  result.browserVersion = ver.Browser?.match(/\d+(?:\.\d+){2,3}/)?.[0];
  mark('WebView2 profile and private DevTools endpoint matched');
  const page = await until('TAURI_PAGE_NOT_READY', async () => {
    const targets = await get('list');
    return targets.find(t => /^https?:\/\/tauri\.localhost\/?$/.test(t.url));
  });
  const ws = new URL(page.webSocketDebuggerUrl);
  check(ws.protocol === 'ws:' && ws.host === local && ws.pathname.startsWith('/devtools/page/'), 'PAGE_MISMATCH');
  socket = new WebSocket(ws);
  await new Promise((resolve, reject) => {
    socket.onopen = resolve;
    socket.onerror = () => reject(new Error('SOCKET_OPEN'));
  });
  socket.onmessage = ({data}) => {
    const reply = JSON.parse(data);
    const callback = requests.get(reply.id);
    if (callback) callback(reply);
  };
  mark('Bound to own tauri.localhost page');
}
function command(method, params = {}) {
  return new Promise((resolve, reject) => {
    const seq = ++id;
    result.protocol[method] = (result.protocol[method] ?? 0) + 1;
    const timer = setTimeout(() => reject(new Error('CDP_TIMEOUT')), 5000);
    requests.set(seq, response => {
      requests.delete(seq);
      clearTimeout(timer);
      if (response.error) reject(new Error('CDP_ERROR'));
      else resolve(response.result);
    });
    socket.send(JSON.stringify({id:seq, method, params}));
  });
}
async function dom(fn) {
  const message = await command('Runtime.evaluate', {
    expression: '(' + fn.toString() + ')()', returnByValue: true, awaitPromise: true,
  });
  check(!message.exceptionDetails, 'DOM_EVALUATION');
  return message.result.value;
}
async function act(label, fn) {
  check(await dom(fn), 'CONTROL_NOT_AVAILABLE');
  result.actions.push(label);
  save();
}
async function ready() {
  return until('TOOL_LIST_NOT_READY', () => dom(() => {
    const root = document.querySelector('.tool-center');
    return root?.querySelector('.tc-layout[aria-busy=false]') &&
      root.querySelectorAll('.tc-options button').length;
  }), 50000);
}
async function layout(kind) {
  const report = await dom(() => {
    const boxes = {};
    const mismatches = [];
    for (const selector of ['.tc-list', '.tc-info', '.tc-stages', '.tc-meta', '.tc-filters', '.tc-info .primary']) {
      const el = document.querySelector(selector);
      const box = el.getBoundingClientRect();
      boxes[selector] = [box.x,box.y,box.width,box.height].map(Math.round);
      if (box.width < 1 || box.height < 1 || box.x < -1 || box.right > innerWidth + 1 ||
        el.scrollWidth > el.clientWidth + 1) mismatches.push(selector);
    }
    const a = document.querySelector('.tc-list').getBoundingClientRect();
    const b = document.querySelector('.tc-info').getBoundingClientRect();
    return {
      width:innerWidth,height:innerHeight,boxes,overflow:mismatches,
      pageWidth:document.documentElement.scrollWidth,
      separate:a.bottom <= b.y + 1 || a.right <= b.x + 1,
      verticalScroll:document.documentElement.scrollHeight > innerHeight,
    };
  });
  result.layouts.push({kind,...report});
  save();
  check(report.separate && !report.overflow.length && report.pageWidth <= report.width + 1, 'HORIZONTAL_LAYOUT');
}
async function test() {
  await connect();
  await until('UI_NOT_READY', () => dom(() => !!document.querySelector('nav.sidebar-nav button[aria-label="工具管理"]')));
  const studio = await dom(() => document.querySelector('.sidebar-footer small')?.textContent);
  check(studio === 'Studio 0.2.8', 'STUDIO_VERSION');
  result.studio = studio;
  mark('Cold start complete');
  if (mode === 'cold-start-only') {
    result.status = 'PASS';
    return;
  }
  check(mode === 'tool-center', 'INVALID_TEST_MODE');
  await act('Open 工具管理', () => {
    const button = document.querySelector('nav.sidebar-nav button[aria-label="工具管理"]');
    if (button) { button.click(); return true; }
  });
  result.initialCount = await ready();
  result.groupCount = await dom(() => document.querySelectorAll('.tc-options section').length);
  check(result.initialCount === 28 && result.groupCount > 1, 'INITIAL_COUNT');
  mark('Received tool inventory');
  await act('刷新', () => {
    const button = [...document.querySelectorAll('.tool-center header button')]
      .find(b => b.textContent.trim() === '刷新');
    if (button && !button.disabled) { button.click(); return true; }
  });
  result.refreshedCount = await ready();
  check(result.refreshedCount === result.initialCount, 'REFRESH_COUNT');
  await until('REFRESH_RECEIPT', () => dom(() =>
    document.querySelector('#tc-logs pre').textContent.split('\n').filter(l => /  scan  目录  /.test(l)).length === 2));
  mark('Two independent scan receipts');
  await act('Select 接口契约', () => {
    const el = document.querySelector('.tc-filters select');
    if ([...el.options].some(option => option.value === '接口契约')) {
      el.value = '接口契约';
      el.dispatchEvent(new Event('change', {bubbles:true}));
      return true;
    }
  });
  result.filteredCount = await ready();
  check(result.filteredCount > 1 && result.filteredCount < result.initialCount, 'FILTER_COUNT');
  await act('Search Hurl', () => {
    const el = document.querySelector('.tc-filters input[type=search]');
    if (el && !el.disabled) {
      Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, 'value').set.call(el,'Hurl');
      el.dispatchEvent(new Event('input', {bubbles:true}));
      return true;
    }
  });
  result.searchCount = await ready();
  check(result.searchCount === 1, 'SEARCH_COUNT');
  const target = await dom(() => ({
    name:document.querySelector('.tc-info h2').textContent,
    path:document.querySelector('.tc-meta code').textContent,
    connection:document.querySelectorAll('.tc-stages dd')[2].textContent,
  }));
  check(target.name === 'Hurl' && target.path.toLowerCase() === expectedPath.toLowerCase(), 'HURL_PATH');
  result.target = 'Hurl';
  result.pathMatchesPinnedFile = true;
  result.before = target.connection;
  check(result.before === '未验证','EXPECTED_FRESH_SESSION');
  mark('Unique Hurl result, isolated lab entry matched');
  await act('Hurl 测试连接', () => {
    const el = document.querySelector('.tc-info .primary');
    if (!el.disabled && el.textContent.trim() === '测试连接' &&
        document.querySelector('.tc-info h2').textContent === 'Hurl') {
      el.click(); return true;
    }
  });
  await until('HURL_TEST_DID_NOT_FINISH', () => dom(() =>
    /  test  hurl  /.test(document.querySelector('#tc-logs pre').textContent)));
  const current = await dom(() => ({
    version:document.querySelectorAll('.tc-meta dd')[1].textContent,
    stages:[...document.querySelectorAll('.tc-stages dd')].map(e => e.textContent),
    message:document.querySelector('.tc-message').textContent,
    logs:document.querySelector('#tc-logs pre').textContent.split('\n'),
  }));
  check(current.logs.length === 3 && current.logs.every(l =>
    /^[0-9 :-]+  (?:scan  目录  已刷新安装和服务状态。|test  hurl  Hurl · (?:检查完成|检测未通过))$/.test(l)), 'LOG_SHAPE');
  result.log = current.logs;
  result.after = Object.fromEntries(positions.map((k,i) => [k,current.stages[i]]));
  result.version = current.version;
  result.repeatedLabel = current.message.includes('Hurl · Hurl');
  mark('Validated the two scans and single Hurl test');
  check(result.version === '8.1.0' && result.after.connection === '可调用' &&
    result.after.installed === '已安装' && result.after.mcp === '不适用', 'HURL_NOT_CALLABLE');
  await layout('Actual isolated WebView2 viewport');
  try {
    for (const [width,height] of [[1180,800],[800,560]]) {
      await command('Emulation.setDeviceMetricsOverride', {width,height,deviceScaleFactor:1,mobile:false});
      await sleep(200);
      await layout('Emulated CSS viewport ' + width + 'x' + height);
    }
  } finally {
    await command('Emulation.clearDeviceMetricsOverride');
  }
  mark('CSS bounds checked without screenshots');
  result.status = 'PASS';
}
try {
  save();
  await test();
} catch (error) {
  result.status = 'FAIL';
  result.failure = /^[A-Z0-9_]+$/.test(error.message) ? error.message : 'AUTOMATION_EXCEPTION';
  process.exitCode = 1;
} finally {
  socket?.close();
  result.endedUTC = new Date().toISOString();
  save();
  console.log(JSON.stringify(result));
}
