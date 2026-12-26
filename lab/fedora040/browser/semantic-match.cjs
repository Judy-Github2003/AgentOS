'use strict';

const { createHash } = require('node:crypto');

// Match only a fresh browser.observe result. A match neither authorizes an
// operation nor verifies its outcome. The browser still checks the live node.
const digest = value => createHash('sha256').update(JSON.stringify(value)).digest('hex');
const missing = reason => ({ status: 'missing', reason });
const label = s => s.normalize('NFC').replace(/\s+/gu, ' ').trim().toLowerCase();
const usableName = s => typeof s === 'string' && s.length < 160 && s.isWellFormed() &&
  !/[\p{Cc}\p{Cf}]/u.test(s) && label(s) !== '';
const validAliases = a => Array.isArray(a) && a.length <= 16 && a.every(usableName);
const actions = ['fill', 'select', 'invoke'];

function read(input) {
  const data = input?.structuredContent?.data ?? input?.data ?? input;
  if (input?.isError || !Array.isArray(data?.controls) || data.controls.length > 128 ||
      typeof data.title !== 'string' || !Array.isArray(data.allowedOrigins) ||
      !data.allowedOrigins.length || !data.allowedOrigins.every(o => typeof o === 'string' && o))
    throw new Error('INVALID_OBSERVATION');
  // 0.4.2 uses the same flag for clipped text and omitted controls. A hidden
  // second match cannot be excluded. Names and titles are also capped silently.
  if (data.truncated || data.title.length >= 256) throw new Error('INCOMPLETE_OBSERVATION');
  const refs = new Set();
  for (const c of data.controls) {
    if (typeof c?.ref !== 'string' || !c.ref || c.ref.length > 80 || refs.has(c.ref) ||
        typeof c.name !== 'string' || typeof c.role !== 'string' || typeof c.type !== 'string' ||
        !Array.isArray(c.actions)) throw new Error('INVALID_OBSERVATION');
    refs.add(c.ref);
  }
  return data;
}

function available(c) {
  if (c.type === 'select') {
    if (c.multiple !== false || !Array.isArray(c.options) || c.options.length > 64 ||
        !c.options.every(o => typeof o?.label === 'string' && o.label.length < 160 &&
          typeof o.value === 'string' && o.value.length <= 512 && typeof o.disabled === 'boolean'))
      return false;
  } else if (c.options !== undefined) return false;
  // inspectDocument caps these values without a separate truncation flag.
  for (const key of ['description', 'placeholder', 'min', 'max', 'step']) {
    if (c[key] !== undefined && (typeof c[key] !== 'string' || c[key].length >= 160)) return false;
  }
  return c.disabled === false && !c.readonly && !c.blocked && !c.truncated &&
    usableName(c.name) && usableName(c.role) && usableName(c.type) &&
    c.actions.length === 1 && actions.includes(c.actions[0]) &&
    !['password', 'hidden', 'file'].includes(c.type);
}

// 0.4.2 doesn't expose the current URL, form owner or submit destination.
// These are page-level corroborating signals only. Never infer a form from
// proximity, and never persist body text, field values or stale node refs.
function context(data, target) {
  // In 0.4.2 required is present (even if false) on edits, selects and checks.
  const peers = data.controls.filter(c => c !== target && Object.hasOwn(c, 'required'));
  if (peers.some(c => c.name.length >= 160) ||
      (!data.title.trim() && !peers.some(c => usableName(c.name)))) return null;
  const fields = peers.map(c => digest([c.role, c.type, label(c.name), c.required])).sort();
  return digest([data.title, [...data.allowedOrigins].sort(), fields]);
}

function constraints(c) {
  // Option identity includes the value-to-label mapping, not the selection.
  const options = c.options?.map(o => digest([o.value, o.label, o.disabled])).sort();
  return digest([c.description, c.placeholder === c.name ? undefined : c.placeholder,
    c.required, c.maxLength, c.min, c.max, c.step, c.multiple, options,
    c.checked, c.pressed, c.expanded, c.selected, c.invalid]);
}

// Aliases must be supplied by the caller, never derived from the page. An
// alias alone cannot turn one invocation into a different business action.
function safeAlias(action, before, after) {
  const sensitive = /password|passcode|secret|token|\botp\b|api[ _-]?key|密码|验证码|密钥|令牌/iu;
  const destructive = /\b(?:delete|remove|erase|reset|pay|payment|transfer)\b|删除|移除|清空|重置|付款|支付|转账/iu;
  const names = (before + ' ' + after).normalize('NFKC');
  if (sensitive.test(names) || destructive.test(names)) return false;
  if (action !== 'invoke') return true;
  return [/^(?:new|add|create) (.+)$/u, /^(?:新建|新增|添加|创建)\s*(.+)$/u,
    /^(?:search|find)( .*)?$/u, /^(?:搜索|查找|查询)(.*)$/u].some(pattern => {
    const from = pattern.exec(before), to = pattern.exec(after);
    return from && to && from[1] === to[1];
  });
}

function learn(observation, ref, aliases = []) {
  const data = read(observation);
  const c = data.controls.find(item => item.ref === ref);
  if (!c) throw new Error('UNKNOWN_REF');
  if (!available(c)) throw new Error('UNAVAILABLE_CONTROL');
  if (!validAliases(aliases)) throw new Error('INVALID_ALIASES');
  const locator = {
    version: 1, role: c.role, type: c.type, action: c.actions[0], name: c.name,
    aliases: [...new Set(aliases)], context: context(data, c), constraints: constraints(c)
  };
  if (!locator.context) throw new Error('INSUFFICIENT_CONTEXT');
  const result = resolve(data, locator);
  if (result.status !== 'exact') throw new Error(result.reason);
  return locator;
}

function resolve(observation, locator) {
  if (locator?.version !== 1 || !usableName(locator.name) || !validAliases(locator.aliases) ||
      !usableName(locator.role) || !usableName(locator.type) || !actions.includes(locator.action) ||
      !locator.context || !locator.constraints) return missing('INVALID_LOCATOR');
  let data;
  try { data = read(observation); }
  catch (error) { return missing(error.message); }
  const original = label(locator.name);
  const names = new Set([original, ...locator.aliases.map(label)]);
  // Count disabled and changed candidates too. An active copy must never win
  // just because the intended control stopped accepting input.
  const matches = data.controls.filter(c => c.role === locator.role && names.has(label(c.name)));
  if (matches.length > 1) return { status: 'ambiguous', reason: 'MULTIPLE_CONTROLS' };
  if (!matches.length) return missing('NO_MATCH');
  const [c] = matches;
  if (!available(c)) return missing('UNAVAILABLE_CONTROL');
  if (c.type !== locator.type || c.actions[0] !== locator.action) return missing('ACTION_CHANGED');
  if (context(data, c) !== locator.context) return missing('CONTEXT_CHANGED');
  if (constraints(c) !== locator.constraints) return missing('CONSTRAINTS_CHANGED');
  if (label(c.name) === original) return { status: 'exact', ref: c.ref, reason: 'SAME_LABEL' };
  if (!safeAlias(locator.action, original, label(c.name))) return missing('UNSAFE_ALIAS');
  return { status: 'recovered', ref: c.ref, reason: 'APPROVED_ALIAS' };
}

module.exports = { learn, resolve };
