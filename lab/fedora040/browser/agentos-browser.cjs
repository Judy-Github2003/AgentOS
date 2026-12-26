#!/usr/bin/env node
'use strict';

const fs = require('node:fs');
const path = require('node:path');
const { randomBytes } = require('node:crypto');
const { once } = require('node:events');

const ROOT = path.dirname(__dirname);
const VERSION = '2025-06-18';
const SERVER = { name: 'agentos-browser', version: '0.4.6' };
const MAX_CONTROLS = 128;
const MAX_LINE = 64 * 1024;
const TIMEOUT = 12_000;
const randomId = () => randomBytes(16).toString('hex');
const instanceId = 'web-' + randomId();

class Failure extends Error {}
function fail(code) { throw new Failure(code); }
function object(v) { return v !== null && typeof v === 'object' && !Array.isArray(v); }

function httpURL(raw) {
  if (typeof raw !== 'string' || !/^https?:\/\//i.test(raw) || /[\x00-\x20\x7f\\]/.test(raw)) return null;
  try {
    const u = new URL(raw);
    if (u.username || u.password || raw.split('/')[2].includes('@')) return null;
    return u;
  } catch { return null; }
}

function readOrigins() {
  try {
    const values = JSON.parse(fs.readFileSync(path.join(__dirname, 'origins.json'), 'utf8'));
    if (!Array.isArray(values) || values.length > 128) return new Set();
    const result = new Set();
    for (const value of values) {
      const u = httpURL(value);
      // Only literal origins. No paths, globs, query, userinfo or URL normalization tricks.
      if (!u || u.origin !== value || value.length > 512 || /[*;,<>]/.test(value)) return new Set();
      result.add(u.origin);
    }
    return result;
  } catch { return new Set(); }
}

const semantic = require('./semantic-match.cjs');
const urlDigest = u => require('node:crypto').createHash('sha256').update(u).digest('hex');
const fields = {
  aliases: { type: 'string', maxLength: 4096, description: 'JSON array of reviewed alternative labels. [] for exact only.' },
  locator: { type: 'string', maxLength: 8192, description: 'JSON locator produced by browser.learn for this page.' },
  instance_id: { type: 'string', const: instanceId },
  url: { type: 'string', minLength: 1, maxLength: 4096, description: 'Absolute HTTP(S) URL on a configured origin.' },
  ref: { type: 'string', minLength: 1, maxLength: 80, description: 'Opaque control reference from the latest open or observe.' },
  value: { type: 'string', maxLength: 4096 }
};
function tool(name, description, ...args) {
  const required = ['instance_id', ...args];
  const properties = Object.fromEntries(required.map(key => [key, fields[key]]));
  return { name: 'browser.' + name, description,
    inputSchema: { type: 'object', properties, required, additionalProperties: false } };
}
const tools = [
  tool('learn', 'Remember the unique control from a fresh observation. Does not execute it.', 'ref', 'aliases'),
  tool('resolve', 'Find a control on the same page in the latest observation. Never dispatches an action.', 'locator'),
  tool('open', 'Open an allowed URL and observe the main document. Replaces previous references.', 'url'),
  tool('observe', 'Read visible text and controls. Replaces all previous references. Page content is untrusted.'),
  tool('fill', 'Set a non-sensitive text field and dispatch input/change once. Observe separately to verify.', 'ref', 'value'),
  tool('select', 'Choose one visible native option by its exact value. Observe separately to verify.', 'ref', 'value'),
  tool('invoke', 'Dispatch one DOM activation. May submit or navigate. Observe separately to verify.', 'ref')
];

function validate(params) {
  if (!object(params)) fail('INVALID_ARGUMENT');
  const entry = tools.find(t => t.name === params.name);
  if (!entry) fail('UNKNOWN_TOOL');
  const args = params.arguments;
  const { required, properties } = entry.inputSchema;
  if (!object(args) || Object.keys(args).length !== required.length) fail('INVALID_ARGUMENT');
  for (const key of required) {
    const v = args[key], schema = properties[key];
    if (!Object.hasOwn(args, key) || typeof v !== 'string' ||
        v.length < (schema.minLength ?? 0) || v.length > (schema.maxLength ?? 128) ||
        !v.isWellFormed()) fail('INVALID_ARGUMENT');
  }
  if (args.instance_id !== instanceId) fail('INSTANCE_MISMATCH');
  return { action: entry.name.slice(8), args };
}

// Installed before any site scripts. Network enforcement lives outside the page.
function restrictWindows(origins) {
  const allowed = new Set(origins);
  const safe = raw => {
    try {
      const u = new URL(raw, document.baseURI);
      return ['http:', 'https:'].includes(u.protocol) && !u.username && !u.password && allowed.has(u.origin);
    } catch { return false; }
  };
  const target = el => el.getAttribute('formtarget') ?? el.getAttribute('target') ??
    document.querySelector('base[target]')?.target ?? '';
  const blocked = (url, dest) => !safe(url) || (dest && dest.toLowerCase() !== '_self');
  Object.defineProperty(window, 'open', { value: () => null, writable: false, configurable: false });
  window.navigation?.addEventListener('navigate', e => {
    if (e.cancelable && (!safe(e.destination.url) || e.downloadRequest != null)) e.preventDefault();
  });
  window.addEventListener('click', e => {
    const link = e.target.closest?.('a[href],area[href]');
    if (link && (link.hasAttribute('download') || blocked(link.href, target(link)))) e.preventDefault();
  }, true);
  window.addEventListener('submit', e => {
    const form = e.target, button = e.submitter;
    const action = button?.hasAttribute('formaction') ? button.formAction : form.action;
    const dest = button?.hasAttribute('formtarget') ? button.formTarget : target(form);
    if (blocked(action, dest)) e.preventDefault();
  }, true);
}

// Playwright evaluates this fixed function once per observation. The returned handle
// keeps actual node identities and their preconditions in a closure, off the DOM.
function inspectDocument({ origins, refs }) {
  const doc = document;
  const url = location.href;
  const records = new Map();
  const controls = [];
  const clean = (v, n = 160) => String(v ?? '').replace(/\s+/gu, ' ').trim().slice(0, n);
  const hidden = 'script,style,template,noscript,head,[hidden],[inert],[aria-hidden="true" i],input[type="hidden" i]';
  const textFields = ['text', 'search', 'email', 'tel', 'url', 'number', 'date', 'time', 'month', 'week', 'datetime-local'];
  const activatable = ['button', 'link', 'checkbox', 'radio', 'switch', 'tab', 'menuitem',
    'menuitemcheckbox', 'menuitemradio', 'option', 'treeitem'];
  const sensitive = /pass[\s_-]*(?:word|code|phrase|wd)|pwd|secret|token|(?:api|access|private|signing)[\s_-]*key|credential|one[\s_-]*time|(?:auth|verification|security|recovery|sms)[\s_-]*code|(?:^|[^a-z])(?:otp|pin|cvc\d?|cvv\d?|ssn|cc|iban|csrf|xsrf|pass)(?:[^a-z]|$)|credit[\s_-]*card|card[\s_-]*(?:no|num|exp|security)|webauthn|密码|口令|密钥|验证码|校验码|动态码|安全码|银行卡|信用卡|身份证|令牌/i;
  function visible(el) {
    if (!el.isConnected || el.ownerDocument !== doc || el.closest(hidden)) return false;
    return el.checkVisibility({ checkOpacity: true, checkVisibilityCSS: true, contentVisibilityAuto: true });
  }
  // Never use body.textContent, label.innerText, or HTML serialization. In particular,
  // a textarea's initial secret can still be a text node after its value has changed.
  function textOf(root, limit) {
    if (!root || root.closest(hidden)) return '';
    const walker = doc.createTreeWalker(root, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT, {
      acceptNode(n) {
        if (n.nodeType === Node.TEXT_NODE) return NodeFilter.FILTER_ACCEPT;
        if (n.matches(hidden + ',input,textarea,select,[contenteditable]:not([contenteditable="false" i]),[role="textbox" i]'))
          return NodeFilter.FILTER_REJECT;
        return NodeFilter.FILTER_SKIP;
      }
    });
    const parts = [];
    let size = 0, n;
    while (size < limit && (n = walker.nextNode())) {
      const parent = n.parentElement;
      if (!parent || !visible(parent) || parent.closest('textarea,select,[contenteditable]:not([contenteditable="false" i]),[role="textbox" i]')) continue;
      const t = clean(n.nodeValue, limit - size);
      if (t) { parts.push(t); size += t.length + 1; }
    }
    return parts.join(' ').slice(0, limit);
  }
  function labelled(el, attr) {
    return clean((el.getAttribute(attr) || '').split(/\s+/).slice(0, 8)
      .map(id => textOf(doc.getElementById(id), 160)).join(' '));
  }
  function sensitiveField(el, name) {
    const security = getComputedStyle(el).webkitTextSecurity;
    if (security && security !== 'none') return true;
    // Hidden labels can be useful for rejecting an input, never for its returned name.
    const rawLabels = Array.from(el.labels ?? [], label => label.textContent);
    const ids = (el.getAttribute('aria-labelledby') || '').split(/\s+/).slice(0, 8);
    const hints = [el.id, el.getAttribute('name'), el.getAttribute('autocomplete'), el.placeholder,
      el.getAttribute('aria-label'), name, el.title, ...rawLabels, ...ids.map(id => doc.getElementById(id)?.textContent)]
      .join(' ').normalize('NFKC');
    return sensitive.test(hints) || sensitive.test(hints.replace(/([a-z])([A-Z])/g, '$1 $2'));
  }
  function hiddenOption(opt) {
    if (opt.closest(hidden) || opt.value.length > 512) return true;
    return [opt, opt.closest('optgroup')].some(node => {
      if (!node) return false;
      const style = getComputedStyle(node);
      return style.display === 'none' || style.visibility !== 'visible' || style.opacity === '0';
    });
  }
  function describe(el) {
    if (!visible(el)) return null;
    const tag = el.localName;
    const input = tag === 'input';
    const type = input || tag === 'button' ? el.type : tag;
    if (input && ['password', 'file', 'hidden'].includes(type)) return null;
    const aria = clean(el.getAttribute('role')).toLowerCase().split(' ')[0];
    const check = input && ['checkbox', 'radio'].includes(type);
    const edit = tag === 'textarea' || (input && textFields.includes(type));
    const select = tag === 'select';
    const link = tag === 'a' && el.hasAttribute('href');
    const button = tag === 'button' || (input && ['button', 'submit', 'reset', 'image'].includes(type));
    const invoke = button || link || check || tag === 'summary' || (!input && !edit && !select && activatable.includes(aria));
    if (!edit && !select && !invoke && !['textbox', 'searchbox', 'combobox', 'listbox', 'slider', 'spinbutton'].includes(aria)) return null;
    const role = aria || (link ? 'link' : check ? type : select ? (el.multiple || el.size > 1 ? 'listbox' : 'combobox')
      : edit ? (type === 'number' ? 'spinbutton' : type === 'search' ? 'searchbox' : 'textbox') : 'button');
    const labels = clean(Array.from(el.labels ?? [], label => textOf(label, 160)).join(' '));
    const ariaName = labelled(el, 'aria-labelledby') || clean(el.getAttribute('aria-label'));
    const name = ariaName || labels || (input && button ? clean(el.alt || el.value || type) : '') ||
      (invoke ? textOf(el, 160) : '') || clean(el.placeholder || el.title || el.getAttribute('name'));
    if ((edit || select || check || el.isContentEditable || !invoke) && sensitiveField(el, name)) return null;
    if (tag === 'label' && el.control) return null; // never indirectly activate a file or masked input
    const disabled = el.matches(':disabled') || !!el.closest('[aria-disabled="true" i]');
    const readonly = !!el.readOnly || el.matches('[aria-readonly="true" i]');
    const info = { role, name, type, disabled, actions: [] };
    const desc = labelled(el, 'aria-describedby');
    if (desc) info.description = desc;
    if (edit || select || check) {
      info.required = !!el.required || el.matches('[aria-required="true" i]');
      info.readonly = readonly;
    }
    if (edit) {
      if (el.maxLength >= 0) info.maxLength = el.maxLength;
      if (el.placeholder) info.placeholder = clean(el.placeholder);
      info.value = el.value.slice(0, 512);
      if (el.value.length > 512) info.truncated = true;
      for (const key of ['min', 'max', 'step']) if (el[key]) info[key] = clean(el[key]);
    }
    if (check) info.checked = el.checked;
    for (const key of ['checked', 'pressed', 'expanded', 'selected', 'invalid']) {
      const value = el.getAttribute('aria-' + key);
      if (['true', 'false', 'mixed'].includes(value)) info[key] = value === 'mixed' ? value : value === 'true';
    }
    const options = [];
    if (select) {
      info.multiple = el.multiple;
      info.options = [];
      for (const opt of el.options) {
        if (hiddenOption(opt)) continue;
        if (options.length === 64) { info.truncated = true; break; }
        options.push(opt);
        info.options.push({ label: clean(opt.label), value: opt.value, selected: opt.selected, disabled: opt.matches(':disabled') });
      }
    }
    let deny = disabled ? 'DISABLED' : readonly ? 'READ_ONLY' : null;
    const form = el.form;
    const submits = button && ['submit', 'image'].includes(type) && form;
    const dest = link ? el.href : submits ? (el.hasAttribute('formaction') ? el.formAction : form.action) : '';
    const target = (link ? el.getAttribute('target') : submits ?
      el.getAttribute('formtarget') ?? form.getAttribute('target') : '') ?? doc.querySelector('base[target]')?.target ?? '';
    if (link || submits) {
      try {
        const u = new URL(dest);
        if (!['http:', 'https:'].includes(u.protocol) || !origins.includes(u.origin) || u.username || u.password) deny = 'ORIGIN_DENIED';
      } catch { deny = 'ORIGIN_DENIED'; }
      if (target && target.toLowerCase() !== '_self') deny = 'POPUP_DENIED';
      if (link && el.hasAttribute('download')) deny = 'DOWNLOAD_DENIED';
    }
    if (select && el.multiple) deny = 'UNSUPPORTED_CONTROL';
    if (!deny) {
      if (edit) info.actions.push('fill');
      else if (select) info.actions.push('select');
      else if (invoke) info.actions.push('invoke');
    }
    if (deny) info.blocked = deny;
    const signature = JSON.stringify([info, tag, el.id, el.getAttribute('name'), dest, target,
      form?.action, form?.method, el.getAttribute('formmethod'), el.getAttribute('autocomplete'),
      el.getAttribute('aria-labelledby'), el.getAttribute('aria-label'), el.getAttribute('pattern'),
      el.getAttribute('value'), edit ? el.value : null]);
    return { info, signature, options, form };
  }
  const candidates = doc.querySelectorAll('input,textarea,select,button,a[href],summary,[role]');
  let truncated = false, remaining = 65536;
  for (const el of candidates) {
    const state = describe(el);
    if (!state) continue;
    remaining -= JSON.stringify(state.info).length + 48;
    if (remaining < 0 || controls.length === refs.length) { truncated = true; break; }
    const ref = refs[controls.length];
    records.set(ref, { el, ...state });
    controls.push({ ref, ...state.info });
  }
  const text = textOf(doc.body, 8193);
  const data = { title: clean(doc.title, 256), text: text.slice(0, 8192), controls, allowedOrigins: origins };
  if (truncated || text.length > 8192) data.truncated = true;
  function perform({ ref, action, value }) {
    const saved = records.get(ref);
    if (!saved || doc !== document || url !== location.href) return 'STALE_REF';
    const { el } = saved;
    const current = describe(el);
    if (!current || saved.signature !== current.signature || current.form !== saved.form ||
        current.options.some((opt, index) => opt !== saved.options[index])) return 'STALE_REF';
    if (current.info.blocked) return current.info.blocked;
    if (!current.info.actions.includes(action)) return 'ACTION_MISMATCH';
    if (action === 'invoke') {
      el.dispatchEvent(new MouseEvent('click', { bubbles: true, cancelable: true, composed: true, view: window }));
    } else {
      if (action === 'select') {
        const matches = current.options.filter(opt => opt.value === value && !opt.matches(':disabled'));
        if (matches.length !== 1) return 'INVALID_OPTION';
        el.selectedIndex = matches[0].index;
      } else {
        if (el.maxLength >= 0 && value.length > el.maxLength) return 'VALUE_TOO_LONG';
        const proto = el.localName === 'textarea' ? HTMLTextAreaElement.prototype : HTMLInputElement.prototype;
        Object.getOwnPropertyDescriptor(proto, 'value').set.call(el, value);
      }
      el.dispatchEvent(new Event('input', { bubbles: true, composed: true }));
      el.dispatchEvent(new Event('change', { bubbles: true }));
    }
    return null;
  }
  return { data, perform };
}

function bounded(promise, ms = TIMEOUT) {
  let timer;
  return Promise.race([promise, new Promise((_, reject) => {
    timer = setTimeout(() => reject(new Error('timeout')), ms);
  })]).finally(() => clearTimeout(timer));
}

class Session {
  origins = readOrigins();
  snapshot = null;
  revision = 0;
  blocked = 0;
  closing = false;
  broken = false;

  allowed(raw) {
    const u = httpURL(raw);
    return u !== null && this.origins.has(u.origin);
  }

  invalidate() {
    this.revision++;
    const old = this.snapshot;
    this.snapshot = null;
    this.lastData = null;
    if (old) void old.dispose().catch(() => {});
  }

  async start(executablePath) {
    // Keep Playwright's automatically generated profile, artifacts, Chromium HOME
    // and the OS cache in a private per-process directory, never the operator's.
    this.temp = fs.mkdtempSync(path.join(__dirname, '.session-'));
    process.env.TMPDIR = process.env.TMP = process.env.TEMP = this.temp;
    for (const key of ['DEBUG', 'PWDEBUG', 'SELENIUM_REMOTE_URL', 'PW_TEST_CONNECT_WS_ENDPOINT',
      'PLAYWRIGHT_CONNECT_URL', 'PLAYWRIGHT_DEBUG_LOG', 'PW_CHROMIUM_ATTACH_TO_OTHER']) delete process.env[key];
    const { chromium } = require('playwright-core');
    const env = { HOME: this.temp, TMPDIR: this.temp, XDG_CONFIG_HOME: this.temp,
      XDG_CACHE_HOME: this.temp, XDG_DATA_HOME: this.temp, LANG: 'C.UTF-8', PATH: process.env.PATH };
    // A fallback for speculative requests and browser traffic outside page routing.
    // Only exact scheme/host/port entries bypass the unresolvable proxy, even on loopback.
    const direct = [...this.origins].map(raw => {
      const u = new URL(raw);
      return u.protocol + '//' + u.hostname + ':' + (u.port || (u.protocol === 'https:' ? '443' : '80'));
    });
    this.browser = await chromium.launch({
      executablePath, headless: true, chromiumSandbox: true, env, timeout: TIMEOUT,
      handleSIGINT: false, handleSIGTERM: false, handleSIGHUP: false,
      ignoreDefaultArgs: ['--disable-popup-blocking'],
      args: ['--disable-quic', '--disable-background-networking',
        '--proxy-server=http://agentos-block.invalid:80',
        '--host-resolver-rules=MAP agentos-block.invalid ~NOTFOUND',
        '--proxy-bypass-list=' + ['<-loopback>', ...direct].join(';')]
    });
    this.browser.on('disconnected', () => { if (!this.closing) this.broken = true; });
    this.context = await this.browser.newContext({
      acceptDownloads: false, serviceWorkers: 'block', bypassCSP: false, permissions: []
    });
    const ctx = this.context;
    ctx.setDefaultTimeout(TIMEOUT);
    await ctx.addInitScript(restrictWindows, [...this.origins]);
    await ctx.routeWebSocket(/.*/, ws => ws.close({ code: 1008 }).catch(() => {}));
    await ctx.route('**/*', async route => {
      try {
        const req = route.request();
        if (this.allowed(req.url()) && req.frame() === this.page.mainFrame()) {
          if (req.isNavigationRequest()) this.invalidate();
          return await route.continue();
        }
      } catch { /* a popup's first request may have no frame */ }
      await route.abort('blockedbyclient').catch(() => {});
    });
    await this.createPage();
  }

  async createPage() {
    const ctx = this.context;
    this.page = await ctx.newPage();
    const page = this.page;
    const rejectPopup = other => {
      if (other !== page) void other.close().catch(() => {});
    };
    ctx.on('page', rejectPopup);
    page.once('close', () => ctx.off('page', rejectPopup));
    page.on('download', download => { void download.cancel().catch(() => {}); });
    page.on('dialog', dialog => { void dialog.dismiss().catch(() => {}); });
    page.on('crash', () => { this.broken = true; this.invalidate(); });
    page.on('framenavigated', frame => {
      if (frame === page.mainFrame()) this.invalidate();
    });

    // A Playwright Route alone is not called again on a server redirect. This
    // independent Fetch session pauses each hop before Chromium sends it.
    const cdp = await ctx.newCDPSession(page);
    cdp.on('Fetch.requestPaused', event => {
      const { requestId, request } = event;
      const ok = this.allowed(request.url);
      if (!ok && event.resourceType === 'Document') this.blocked++;
      const command = ok ? cdp.send('Fetch.continueRequest', { requestId }) :
        cdp.send('Fetch.failRequest', { requestId, errorReason: 'BlockedByClient' });
      void command.catch(() => {}); // target may already have gone away
    });
    await cdp.send('Fetch.enable', { patterns: [{ urlPattern: '*', requestStage: 'Request' }] });
  }

  async discardPage() {
    // A blocked redirect or attachment can still commit Chromium's error document
    // after goto rejects. Do not let that commit interrupt the next caller's open.
    this.invalidate();
    try {
      await bounded(this.page.close());
      await bounded(this.createPage());
    } catch { this.broken = true; }
  }

  async observe() {
    this.invalidate();
    if (!this.allowed(this.page.url())) fail('NO_PAGE');
    const revision = this.revision;
    let handle;
    try {
      handle = await bounded(this.page.evaluateHandle(inspectDocument, {
        origins: [...this.origins], refs: Array.from({ length: MAX_CONTROLS }, () => 'r-' + randomId())
      }));
      const data = await bounded(handle.evaluate(state => state.data));
      if (revision !== this.revision || !this.allowed(this.page.url())) fail('PAGE_CHANGED');
      this.snapshot = handle;
      this.lastData = { data, page: urlDigest(this.page.url()) };
      return data;
    } catch {
      if (handle) void handle.dispose().catch(() => {});
      fail('PAGE_CHANGED');
    }
  }

  async call(params) {
    const { action, args } = validate(params);
    if (action === 'open' && !this.allowed(args.url)) fail('ORIGIN_DENIED');
    if (this.broken || !this.page || this.page.isClosed() || !this.browser.isConnected()) fail('BROWSER_UNAVAILABLE');
    if (action === 'open') {
      this.invalidate();
      const before = this.blocked;
      try {
        await this.page.goto(args.url, { waitUntil: 'domcontentloaded', timeout: TIMEOUT });
      } catch (e) {
        const code = this.blocked !== before ? 'ORIGIN_DENIED' :
          /Download is starting/.test(e.message) ? 'DOWNLOAD_DENIED' : 'NAVIGATION_FAILED';
        await this.discardPage();
        fail(code);
      }
      if (!this.allowed(this.page.url())) {
        await this.discardPage();
        fail('ORIGIN_DENIED');
      }
      return this.observe();
    }
    if (action === 'observe') return this.observe();
    if (!this.snapshot || !this.allowed(this.page.url())) fail('STALE_REF');
    if (action === 'learn' || action === 'resolve') {
      if (!this.lastData || urlDigest(this.page.url()) !== this.lastData.page) fail('STALE_REF');
      const { data, page } = this.lastData;
      try {
        if (action === 'learn') {
          const selector = semantic.learn(data, args.ref, JSON.parse(args.aliases));
          return { locator: JSON.stringify({ page, selector }) };
        }
        const saved = JSON.parse(args.locator);
        if (saved?.page !== page) return {status:'missing', reason:'PAGE_CHANGED'};
        return semantic.resolve(data, saved.selector);
      } catch { fail('INVALID_LOCATOR'); }
    }
    let error;
    try {
      error = await bounded(this.snapshot.evaluate((state, command) => state.perform(command),
        { action, ref: args.ref, value: args.value }));
    } catch {
      this.invalidate();
      fail('WRITE_UNCERTAIN');
    }
    if (error) fail(error);
    return { dispatched: true, verify: 'browser.observe' };
  }

  async close() {
    this.closing = true;
    this.invalidate();
    let clean = !!this.browser?.isConnected() && !!this.context;
    if (this.context) {
      try { await bounded(this.context.close()); } catch { clean = false; }
    }
    if (this.browser) {
      if (!this.browser.isConnected()) clean = false;
      try { await bounded(this.browser.close(), 35_000); } catch { clean = false; }
      if (this.browser.isConnected()) return false;
    }
    if (!this.temp) return false;
    // Only our own mkdtemp tree. Playwright normally already removed its profile.
    fs.rmSync(this.temp, { recursive: true, force: true, maxRetries: 3 });
    return clean && !fs.existsSync(this.temp);
  }
}

function rpcError(id, code, message) {
  return { jsonrpc: '2.0', id, error: { code, message } };
}

async function respond(session, message) {
  if (!object(message) || message.jsonrpc !== '2.0' || typeof message.method !== 'string' ||
      (Object.hasOwn(message, 'id') && typeof message.id !== 'string' && !Number.isSafeInteger(message.id)))
    return rpcError(null, -32600, 'INVALID_REQUEST');
  if (!Object.hasOwn(message, 'id')) return; // including notifications/initialized
  const { id, method, params } = message;
  const reply = result => ({ jsonrpc: '2.0', id, result });
  switch (method) {
    case 'initialize':
      return reply({ protocolVersion: VERSION, capabilities: { tools: {} }, serverInfo: SERVER });
    case 'ping': return reply({});
    case 'tools/list': return reply({ tools });
    case 'tools/call': {
      try {
        const structuredContent = { instance_id: instanceId, data: await session.call(params) };
        return reply({ content: [{ type: 'text', text: JSON.stringify(structuredContent) }],
          structuredContent, isError: false });
      } catch (e) {
        const code = e instanceof Failure ? e.message : 'BROWSER_ERROR';
        return reply({ isError: true, content: [{ type: 'text', text: code }] });
      }
    }
    default: return rpcError(id, -32601, 'METHOD_NOT_FOUND');
  }
}

// Serial execution, backpressure on both streams and a hard byte cap even if
// a client never sends the final newline. No request or exception text is logged.
async function* lines(stream) {
  let parts = [], length = 0;
  for await (const chunk of stream) {
    let offset = 0;
    while (offset < chunk.length) {
      const lf = chunk.indexOf(10, offset);
      const end = lf < 0 ? chunk.length : lf;
      length += end - offset;
      if (length <= MAX_LINE) parts.push(chunk.subarray(offset, end));
      if (lf < 0) break;
      yield length <= MAX_LINE ? Buffer.concat(parts).toString('utf8') : null;
      parts = [];
      length = 0;
      offset = lf + 1;
    }
  }
  if (length) yield length <= MAX_LINE ? Buffer.concat(parts).toString('utf8') : null;
}

async function main() {
  const workspace = process.env.AGENTOS_WORKSPACE_ID;
  const executable = process.env.AGENTOS_CHROMIUM;
  if (!/^ws-[a-f0-9]{32}$/.test(workspace ?? '') || !executable || !path.isAbsolute(executable))
    fail('INVALID_ENV');
  const session = new Session();
  const stop = () => process.stdin.destroy();
  for (const signal of ['SIGINT', 'SIGHUP', 'SIGTERM']) process.once(signal, stop);
  process.stdout.on('error', stop);
  try {
    try { await session.start(executable); }
    catch {
      session.broken = true;
      process.stderr.write('BROWSER_START_FAILED\n');
      process.exitCode = 1;
    }
    for await (const line of lines(process.stdin)) {
      if (line === '') continue;
      let response;
      if (line === null) response = rpcError(null, -32600, 'REQUEST_TOO_LARGE');
      else {
        let message;
        try { message = JSON.parse(line); }
        catch { response = rpcError(null, -32700, 'PARSE_ERROR'); }
        if (!response) response = await respond(session, message);
      }
      if (response && !process.stdout.write(JSON.stringify(response) + '\n')) await once(process.stdout, 'drain');
    }
  } finally {
    if (await session.close()) {
      const record = { id: instanceId, workspace_id: workspace, profile: 'browser', state: 'stopped',
        supervisorExited: true, removed: true };
      fs.appendFileSync(path.join(ROOT, 'logs', 'lan-sessions.jsonl'), JSON.stringify(record) + '\n', {
        flag: fs.constants.O_WRONLY | fs.constants.O_CREAT | fs.constants.O_APPEND | fs.constants.O_NOFOLLOW, mode: 0o600
      });
    } else fail('CLEANUP_UNCONFIRMED');
  }
}

if (require.main === module) main().catch(e => {
  process.stderr.write((e instanceof Failure ? e.message : 'SESSION_FAILED') + '\n');
  process.exitCode = 1;
});

// Local installation check shares exactly the same origin parser as the MCP server.
module.exports = { readOrigins };
