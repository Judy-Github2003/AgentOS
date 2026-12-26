#!/usr/bin/env node
'use strict';

const assert = require('node:assert/strict');
const { fork } = require('node:child_process');
const { EventEmitter, once } = require('node:events');
const fs = require('node:fs');
const http = require('node:http');
const path = require('node:path');
const { createInterface } = require('node:readline');
const { setTimeout: delay } = require('node:timers/promises');

const SERVICE = path.join(__dirname, 'agentos-browser.cjs');
const CONFIG = path.join(__dirname, 'origins.json');
const LOG = path.resolve(__dirname, '../logs/lan-sessions.jsonl');
const WORKSPACE = 'ws-' + 'a5'.repeat(16);
const ORIGIN = 'http://127.0.0.1:18742';
const PROTOCOL = '2025-06-18';

// Preloaded only by this test's forked child. Capture the exact audit append
// over a separate IPC channel without touching the operator's log or config.
function preload(mode) {
  const append = fs.appendFileSync;
  let chromiumProcess;
  fs.appendFileSync = (file, line, opts) => {
    if (file !== LOG) return append(file, line, opts);
    assert.equal(opts.mode, 0o600);
    assert.ok(opts.flag & fs.constants.O_APPEND);
    assert.ok(!fs.existsSync(process.env.TMPDIR));
    if (mode === 'real') {
      assert.ok(chromiumProcess, 'Chromium was not launched');
      assert.equal(chromiumProcess.exitCode, 0, 'audit must follow browser process exit');
    }
    assert.equal(line.split('\n').length, 2);
    assert.ok(line.endsWith('\n'));
    process.send(JSON.parse(line));
  };
  if (mode === 'real') {
    const childProcess = require('node:child_process');
    const spawn = childProcess.spawn;
    childProcess.spawn = (file, args, opts) => {
      if (file !== process.env.AGENTOS_CHROMIUM) return spawn(file, args, opts);
      assert.ok(!chromiumProcess, 'launch must be independent and occur only once');
      assert.ok(args.includes('--remote-debugging-pipe'));
      assert.ok(!args.some(a => /^--(?:no-sandbox|remote-debugging-port)/.test(a)));
      const profile = args.find(a => a.startsWith('--user-data-dir=')).slice('--user-data-dir='.length);
      assert.equal(path.dirname(profile), process.env.TMPDIR);
      assert.equal(opts.env.HOME, process.env.TMPDIR);
      chromiumProcess = spawn(file, args, opts);
      return chromiumProcess;
    };
    return;
  }
  const read = fs.readFileSync;
  fs.readFileSync = (file, ...rest) => {
    if (file !== CONFIG) return read(file, ...rest);
    if (mode === 'badOrigins') return JSON.stringify([ORIGIN, ORIGIN + '/not-an-origin']);
    if (mode === 'missingOrigins') throw new Error('ENOENT');
    return JSON.stringify([ORIGIN]);
  };
  const { chromium } = require('playwright-core');
  chromium.launch = async opts => {
    assert.equal(opts.headless, true);
    assert.equal(opts.chromiumSandbox, true);
    assert.equal(opts.env.HOME, process.env.TMPDIR);
    assert.equal(opts.args.some(a => /no-sandbox|remote-debugging-port/.test(a)), false);
    const browser = new EventEmitter(), context = new EventEmitter(), page = new EventEmitter();
    let connected = true, contextClosed = false, attempts = 0;
    browser.isConnected = () => connected;
    browser.newContext = async opts => {
      assert.equal(opts.acceptDownloads, false);
      assert.equal(opts.serviceWorkers, 'block');
      return context;
    };
    browser.close = async () => {
      assert.ok(contextClosed);
      connected = false;
      if (mode === 'failedClose') throw new Error('NOT_FOR_LOG');
      browser.emit('disconnected');
    };
    context.newPage = async () => page;
    context.close = async () => { contextClosed = true; };
    context.route = context.routeWebSocket = context.setDefaultTimeout = context.addInitScript = () => {};
    context.newCDPSession = async () => Object.assign(new EventEmitter(), { send: async () => {} });
    let url = 'about:blank';
    page.url = () => url;
    page.mainFrame = () => page;
    page.isClosed = () => false;
    page.goto = async target => { url = target; page.emit('framenavigated', page); };
    page.evaluateHandle = async (_, { refs }) => ({
      dispose: async () => {},
      async evaluate(fn, command) {
        if (!command) return { title: 'mock', text: '', controls: [{ ref: refs[0] }], attempts };
        attempts++;
        throw new Error('NOT_FOR_LOG');
      }
    });
    return browser;
  };
}

function start(mode) {
  const child = fork(SERVICE, [], { silent: true, execArgv: ['--require', __filename],
    env: { ...process.env, AGENTOS_WORKSPACE_ID: WORKSPACE, AGENTOS_TEST_MODE: mode,
      AGENTOS_CHROMIUM: mode === 'real' ? process.env.AGENTOS_CHROMIUM : SERVICE } });
  const replies = createInterface({ input: child.stdout, crlfDelay: Infinity })[Symbol.asyncIterator]();
  const records = [];
  let diagnostic = '', sequence = 0, instance;
  child.on('message', line => records.push(line));
  child.stderr.on('data', bytes => { diagnostic += bytes; });
  const exit = once(child, 'close');
  async function raw(line) {
    child.stdin.write(line + '\n');
    const { value, done } = await replies.next();
    assert.ok(!done, 'MCP closed: ' + diagnostic);
    return JSON.parse(value);
  }
  async function rpc(method, params) {
    const id = ++sequence;
    const reply = await raw(JSON.stringify({ jsonrpc: '2.0', id, method, params }));
    assert.equal(reply.jsonrpc, '2.0');
    assert.equal(reply.id, id);
    assert.equal(reply.error, undefined);
    return reply.result;
  }
  async function connect() {
    const hello = await rpc('initialize', { protocolVersion: PROTOCOL, capabilities: {}, clientInfo: { name: 'test', version: '1' } });
    assert.deepEqual(hello.serverInfo, { name: 'agentos-browser', version: '0.4.6' });
    assert.equal(hello.protocolVersion, PROTOCOL);
    child.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n');
    assert.deepEqual(await rpc('ping'), {});
    const { tools } = await rpc('tools/list');
    assert.deepEqual(tools.map(t => t.name), ['browser.learn', 'browser.resolve', 'browser.open', 'browser.observe', 'browser.fill', 'browser.select', 'browser.invoke']);
    instance = tools[0].inputSchema.properties.instance_id.const;
    assert.match(instance, /^web-[a-f0-9]{32}$/);
    for (const { inputSchema: schema } of tools) {
      assert.equal(schema.properties.instance_id.const, instance);
      assert.deepEqual(schema.required, Object.keys(schema.properties));
      assert.equal(schema.additionalProperties, false);
    }
    return instance;
  }
  async function call(action, args = {}, error) {
    const result = await rpc('tools/call', { name: 'browser.' + action, arguments: { instance_id: instance, ...args } });
    if (error) {
      assert.equal(result.isError, true, action);
      assert.match(result.content[0].text, error instanceof RegExp ? error : new RegExp('^' + error + '$'));
      assert.equal(result.structuredContent, undefined);
      return;
    }
    assert.equal(result.isError, false, action + ' failed: ' + result.content[0].text.slice(0, 80) + ' ' + diagnostic);
    assert.deepEqual(JSON.parse(result.content[0].text), result.structuredContent);
    assert.equal(result.structuredContent.instance_id, instance);
    return result.structuredContent.data;
  }
  async function finish(check) {
    child.stdin.end();
    const [code, signal] = await exit;
    if (!check) return;
    assert.equal(signal, null);
    assert.equal((await replies.next()).done, true);
    if (mode === 'failedClose') {
      assert.notEqual(code, 0);
      assert.deepEqual(records, []);
      assert.equal(diagnostic, 'CLEANUP_UNCONFIRMED\n');
    } else {
      assert.equal(code, 0, diagnostic);
      assert.equal(diagnostic, '');
      assert.deepEqual(records, [{ id: instance, workspace_id: WORKSPACE, profile: 'browser',
        state: 'stopped', supervisorExited: true, removed: true }]);
    }
  }
  return { raw, rpc, connect, call, finish };
}

async function run(mode, test) {
  const client = start(mode);
  let ok = false;
  try {
    const id = await client.connect();
    await test(client, id);
    ok = true;
  } finally { await client.finish(ok); }
}

async function mockTests() {
  const sessions = new Set();
  for (const mode of ['mock', 'badOrigins', 'missingOrigins', 'failedClose']) {
    await run(mode, async ({ raw, rpc, call }, id) => {
      assert.ok(!sessions.has(id));
      sessions.add(id);
      assert.equal((await raw('{')).error.code, -32700);
      assert.equal((await raw('x'.repeat(66000))).error.code, -32600);
      assert.deepEqual(await rpc('ping'), {});
      await call('observe', { instance_id: 'web-wrong' }, 'INSTANCE_MISMATCH');
      await call('observe', { js: 'NOT_FOR_LOG' }, 'INVALID_ARGUMENT');
      await call('fill', { ref: 'r' }, 'INVALID_ARGUMENT');
      await call('select', { ref: 'r', value: 1 }, 'INVALID_ARGUMENT');
      await call('invoke', { ref: 'r', selector: 'input' }, 'INVALID_ARGUMENT');
      await call('setOrigins', { origins: [ORIGIN] }, 'UNKNOWN_TOOL');
      for (const url of ['file:///blocked', 'data:,blocked', 'javascript:void(0)', 'blob:' + ORIGIN + '/x',
        'http://127.0.0.1:18743/', 'http://test@127.0.0.1:18742/', 'https://127.0.0.1:18742/'])
        await call('open', { url }, 'ORIGIN_DENIED');
      if (mode !== 'mock') return call('open', { url: ORIGIN }, mode === 'failedClose' ? undefined : 'ORIGIN_DENIED');
      await call('observe', {}, 'NO_PAGE');
      const first = await call('open', { url: ORIGIN });
      const ref = first.controls[0].ref;
      await call('fill', { ref, value: 'NOT_FOR_LOG' }, 'WRITE_UNCERTAIN');
      await call('fill', { ref, value: 'NOT_FOR_LOG' }, 'STALE_REF');
      assert.equal((await call('observe')).attempts, 1);
    });
  }
  console.log('PASS mock: stdio, schemas, scope, deny-by-default, uncertain write, EOF, failed close');
}

function fixture(other) {
  return `<!doctype html><html lang="zh"><meta charset="utf-8"><title>合成表单</title>
    <body><h1>工单录入</h1>
    <div hidden>HIDE_1<button>HIDE_2</button></div><span aria-hidden="true">HIDE_3</span>
    <p style="display:none">HIDE_4</p><p style="opacity:0">HIDE_5</p>
    <input type="password" aria-label="HIDE_6" value="HIDE_7"><input type="file" aria-label="HIDE_8">
    <input type="hidden" value="HIDE_9"><input autocomplete="one-time-code" value="HIDE_10">
    <textarea name="api_key">HIDE_11</textarea><div role="textbox" contenteditable aria-label="密码">HIDE_12</div>
    <span hidden id="private">密码</span><input aria-labelledby="private" value="HIDE_16">
    <input autocomplete="cc-number" value="HIDE_17"><input id="accessKey" value="HIDE_18">
    <input style="-webkit-text-security:disc" value="HIDE_19"><input id="otpCode" value="HIDE_20">
    <form id="ticket" action="/done">
      <label for="subject">主题<span hidden>HIDE_13</span></label><input required id="subject" name="subject" maxlength="12">
      <label>说明<textarea id="memo"></textarea></label>
      <span id="priority">优先级</span><select id="level" aria-labelledby="priority">
        <option value="a">一般</option><option value="b">紧急</option><option disabled value="c">其他</option>
        <option hidden value="HIDE_14">HIDE_15</option>
        <optgroup style="display:none"><option value="HIDE_21">HIDE_22</option></optgroup></select>
      <label><input type="checkbox" id="flag">标记</label><button>提交</button>
    </form>
    <input readonly aria-label="只读"><button disabled>禁用</button>
    <div role="button" aria-label="更新" id="save">更新工单</div>
    <button id="replace">替换</button><button id="rename">改名</button>
    <button id="nav">片段</button><button id="popup">窗口</button>
    <input id="mutable" aria-label="变更字段"><button id="mask">切换密码</button>
    <a href="/next">下一页</a><a href="${other}/link">越界</a><a href="/new" target="_blank">新窗口</a>
    <a href="/file" download>下载</a><a href="javascript:void(0)">脚本</a>
    <iframe hidden src="/child"></iframe>
    <p id="result"></p><p id="events"></p>
    <script>
      const get = id => document.getElementById(id);
      for (const id of ['subject','memo','level','flag']) for (const event of ['input','change']) {
        get(id).addEventListener(event, () => get('events').append(id + '-' + event + ' '));
      }
      let saves = 0;
      get('save').onclick = () => get('result').textContent = [++saves, get('subject').value,
        get('memo').value, get('level').value, get('flag').checked].join('|');
      get('replace').onclick = () => get('subject').replaceWith(get('subject').cloneNode(true));
      get('rename').onclick = () => get('memo').setAttribute('aria-label','改后的说明');
      get('nav').onclick = () => location.hash = 'moved';
      get('mask').onclick = () => get('mutable').type = 'password';
      get('popup').onclick = () => { get('result').textContent = window.open('/new') ? 'opened' : 'blocked'; };
      if (navigator.serviceWorker) Promise.resolve().then(() => navigator.serviceWorker.register('/sw.js')).catch(()=>{});
      new WebSocket('ws://' + location.host + '/ws');
      fetch('/same').then(r => r.text()).then(t => get('events').append(t));
      for (const url of ['${other}/fetch','/escape']) fetch(url).catch(()=>{});
    </script>
    <img src="${other}/image"><img src="/escape-image">
    </body></html>`;
}

async function serve(handler, port = 0) {
  const server = http.createServer(handler);
  server.listen(port, '127.0.0.1');
  await once(server, 'listening');
  return server;
}

function field(data, name) {
  const item = data.controls.find(c => c.name === name);
  assert.ok(item, 'missing ' + name + ' in ' + JSON.stringify(data.controls.map(c => c.name)));
  return item;
}

async function realTests() {
  assert.ok(process.env.AGENTOS_CHROMIUM && fs.existsSync(process.env.AGENTOS_CHROMIUM), 'Set AGENTOS_CHROMIUM to the supplied executable');
  assert.deepEqual(JSON.parse(fs.readFileSync(CONFIG, 'utf8')), [ORIGIN], 'Integration tests need the dedicated loopback-only origins.json');
  const hits = [], outbound = [];
  const trap = await serve((req, res) => { outbound.push(req.url); res.end('blocked'); });
  const other = 'http://127.0.0.1:' + trap.address().port;
  let source;
  try {
    source = await serve((req, res) => {
      const url = new URL(req.url, ORIGIN);
      const route = url.pathname;
      hits.push(route);
      if (route.startsWith('/escape') || route === '/redirect') {
        res.writeHead(302, { Location: (route === '/redirect' ? ORIGIN : other) + '/next' });
        return res.end();
      }
      if (route === '/same') return res.end('LOCAL_OK');
      if (route === '/sw.js') { res.setHeader('Content-Type', 'application/javascript'); return res.end(''); }
      if (route === '/attachment') res.setHeader('Content-Disposition', 'attachment; filename="test.txt"');
      res.setHeader('Content-Type', 'text/html; charset=utf-8');
      if (route === '/') return res.end(fixture(other));
      if (route === '/long') return res.end('<p>' + 'x'.repeat(9000) + '</p>' + '<button>test</button>'.repeat(160));
      if (route === '/store') return res.end('<body><script>document.body.append(localStorage.demo || "fresh");localStorage.demo="used";</script></body>');
      res.end('<title>完成</title><p>OK</p><button>返回</button>');
    }, 18742);
    await run('real', async ({ call }) => {
      const open = suffix => call('open', { url: ORIGIN + suffix });
      const observe = () => call('observe');
      const invoke = (d, name, error) => call('invoke', { ref: field(d, name).ref }, error);
      const until = async predicate => {
        for (let i = 0; i < 40; ++i) {
          await delay(40);
          const data = await observe();
          if (predicate(data)) return data;
        }
        assert.fail('page did not reach expected state');
      };
      await call('open', { url: other + '/direct' }, 'ORIGIN_DENIED');
      const d = await open('/');
      assert.equal(d.title, '合成表单');
      assert.match(d.text, /工单录入/);
      assert.deepEqual(d.allowedOrigins, [ORIGIN]);
      assert.doesNotMatch(JSON.stringify(d), /HIDE_/);
      assert.equal(new Set(d.controls.map(c => c.ref)).size, d.controls.length);
      const subject = field(d, '主题');
      const learned = await call('learn', {ref:subject.ref, aliases:'["主题名称"]'});
      assert.equal((await call('resolve', {locator:learned.locator})).ref,subject.ref);
      assert.equal((await call('resolve', {locator:'{}'})).status,'missing');
      await call('learn', {ref:subject.ref,aliases:'bad'},'INVALID_LOCATOR');
      assert.equal(subject.required, true);
      assert.equal(subject.role, 'textbox');
      assert.equal(subject.maxLength, 12);
      assert.deepEqual(field(d, '优先级').options.map(o => o.value), ['a', 'b', 'c']);
      await call('fill', { ref: '#subject', value: 'x' }, 'STALE_REF');
      await call('fill', { ref: subject.ref, value: 'x'.repeat(13) }, 'VALUE_TOO_LONG');
      await call('fill', { ref: field(d, '只读').ref, value: 'x' }, 'READ_ONLY');
      await invoke(d, '禁用', 'DISABLED');
      await invoke(d, '越界', 'ORIGIN_DENIED');
      await invoke(d, '脚本', 'ORIGIN_DENIED');
      await invoke(d, '下载', 'DOWNLOAD_DENIED');
      await invoke(d, '新窗口', 'POPUP_DENIED');
      await invoke(d, '主题', 'ACTION_MISMATCH');
      await call('select', { ref: field(d, '优先级').ref, value: 'c' }, 'INVALID_OPTION');
      for (const [action, name, value] of [['fill','主题','合成'], ['fill','说明','测试'], ['select','优先级','b']]) {
        assert.deepEqual(await call(action, { ref: field(d, name).ref, value }), { dispatched: true, verify: 'browser.observe' });
      }
      await invoke(d, '标记');
      await invoke(d, '更新');
      const changed = await until(data => data.text.includes('LOCAL_OK'));
      assert.match(changed.text, /1\|合成\|测试\|b\|true/);
      for (const name of ['subject', 'memo', 'level', 'flag'])
        assert.ok(changed.text.includes(name + '-input ' + name + '-change'), 'event order ' + name);
      assert.equal(field(changed, '主题').value, '合成');
      assert.equal(field(changed, '标记').checked, true);
      assert.equal(field(changed, '优先级').options[1].selected, true);
      await invoke(d, '更新', 'STALE_REF');
      await invoke(changed, '替换');
      await call('fill', { ref: field(changed, '主题').ref, value: 'oops' }, 'STALE_REF');
      await invoke(changed, '改名');
      await call('fill', { ref: field(changed, '说明').ref, value: 'oops' }, 'STALE_REF');
      await invoke(changed, '切换密码');
      await call('fill', { ref: field(changed, '变更字段').ref, value: 'oops' }, 'STALE_REF');
      await invoke(changed, '窗口');
      const after = await observe();
      assert.match(after.text, /blocked/);
      assert.ok(!after.controls.some(c => c.name === '变更字段'));
      await invoke(after, '片段');
      await delay(80);
      await invoke(after, '更新', 'STALE_REF');
      const form = await observe();
      await invoke(form, '提交');
      await until(data => data.title === '完成');
      assert.equal(hits.filter(h => h === '/done').length, 1);
      await invoke(form, '提交', 'STALE_REF');
      const links = await open('/');
      await invoke(links, '下一页');
      await until(data => data.title === '完成');
      assert.equal(hits.filter(h => h === '/next').length, 1);
      assert.equal((await open('/redirect')).title, '完成');
      await call('open', { url: ORIGIN + '/escape' }, 'ORIGIN_DENIED');
      await call('observe', {}, 'NO_PAGE');
      await call('open', { url: ORIGIN + '/attachment' }, /^(DOWNLOAD_DENIED|NAVIGATION_FAILED)$/);
      await call('observe', {}, 'NO_PAGE');
      const large = await open('/long');
      assert.equal(large.controls.length, 128);
      assert.equal(large.text.length, 8192);
      assert.equal(large.truncated, true);
      assert.equal((await open('/store')).text, 'fresh');
      assert.equal((await open('/store')).text, 'used');
    });
    await run('real', async ({ call }) => {
      assert.equal((await call('open', { url: ORIGIN + '/store' })).text, 'fresh');
    });
    assert.deepEqual(outbound, [], 'disallowed origin reached');
    for (const route of ['/new', '/file', '/sw.js', '/ws', '/child']) assert.ok(!hits.includes(route), 'unexpected ' + route);
    for (const route of ['/escape-image', '/escape', '/same', '/done']) assert.ok(hits.includes(route), 'missing ' + route);
    console.log('PASS Chromium: semantics, events, stale refs, policy, redirects, isolated sessions and EOF');
  } finally {
    for (const s of [source, trap]) {
      if (!s) continue;
      s.closeAllConnections();
      await new Promise(resolve => s.close(resolve));
    }
  }
}

if (require.main === module) {
  (async () => {
    await mockTests();
    if (!process.argv.includes('--mock')) await realTests();
  })().catch(error => { console.error(error); process.exitCode = 1; });
} else if (process.env.AGENTOS_TEST_MODE) preload(process.env.AGENTOS_TEST_MODE);
