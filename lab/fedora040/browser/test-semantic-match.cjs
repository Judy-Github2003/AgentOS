'use strict';

const test = require('node:test');
const assert = require('node:assert/strict');
const { learn, resolve } = require('./semantic-match.cjs');

// Synthetic browser.observe data in the 0.4.2 inspectDocument shape. Every
// observation has fresh opaque refs, including after a no-op refresh.
let sequence = 0;
function observe(...controls) {
  return {
    title: '合成表单', text: '工单录入 BODY_SENTINEL', allowedOrigins: ['http://127.0.0.1:18742'],
    controls: controls.map(c => ({ ...c, ref: 'r-' + (++sequence).toString(16).padStart(32, '0') }))
  };
}
const button = (name = 'New Task') => ({ role: 'button', name, type: 'button', disabled: false, actions: ['invoke'] });
const field = (name = '主题') => ({
  role: 'textbox', name, type: 'text', disabled: false, actions: ['fill'],
  required: true, readonly: false, maxLength: 12, value: 'SECRET_VALUE'
});
const priority = {
  role: 'combobox', name: '优先级', type: 'select', disabled: false, actions: ['select'],
  required: false, readonly: false, multiple: false, options: [
    { label: '一般', value: 'OPTION_A', selected: true, disabled: false },
    { label: '紧急', value: 'OPTION_B', selected: false, disabled: false },
    { label: '其他', value: 'OPTION_C', selected: false, disabled: true }
  ]
};
function first(data, aliases) { return learn(data, data.controls[0].ref, aliases); }
function denied(data, locator, status = 'missing') {
  const result = resolve(data, locator);
  assert.equal(result.status, status, result.reason);
  assert.ok(result.reason);
  assert.equal(Object.hasOwn(result, 'ref'), false);
}

test('0.4.2 MCP reply round-trips a JSON locator without current refs, input or page text', () => {
  const page = observe(field(), priority, button());
  const reply = { isError: false, structuredContent: { instance_id: 'web-' + '1'.repeat(32), data: page } };
  const saved = JSON.stringify(learn(reply, page.controls[0].ref));
  assert.doesNotMatch(saved, /r-[a-f0-9]{32}|web-[a-f0-9]{32}|SECRET_VALUE|BODY_SENTINEL|OPTION_/);
  const next = observe(button('帮助'), button(), priority, { ...field(), value: 'changed' });
  const result = resolve({ ...reply.structuredContent, data: next }, JSON.parse(saved));
  assert.equal(result.status, 'exact');
  assert.equal(result.ref, next.controls[3].ref);
});

for (const [control, a, b] of [[button, 'New Task', 'Add Task'], [button, '新建任务', '添加任务'],
  [field, 'Username', 'Username or email']]) {
  for (const [from, to] of [[a, b], [b, a]]) {
    test('explicit alias ' + from + ' → ' + to + ' survives reordering', () => {
      const old = observe(control(from), priority, button('帮助'));
      const next = observe(button('帮助'), priority, control(to));
      denied(next, first(old)); // caller must opt in
      const result = resolve(next, first(old, [to]));
      assert.equal(result.status, 'recovered');
      assert.equal(result.ref, next.controls[2].ref);
    });
  }
}

test('an old ref reused for a different identity cannot override fresh semantics', () => {
  const old = observe(button());
  const next = observe(button('Delete Task'), button('Add Task'));
  next.controls[0].ref = old.controls[0].ref;
  const locator = first(old, ['Add Task']);
  denied({ ...next, controls: [next.controls[0]] }, locator);
  const result = resolve(next, locator);
  assert.equal(result.status, 'recovered');
  assert.equal(result.ref, next.controls[1].ref);
});

test('an alias cannot switch the action, object, polarity or sensitive field', () => {
  for (const [from, to] of [['New Task', 'Delete Task'], ['New Task', 'Do not add task'],
    ['New Task', 'Add User'], ['New Task', 'Add Task and delete all'], ['新建任务', '删除任务'],
    ['新建任务', '添加任务并支付'], ['新建任务', '添加用户'], ['查看', '确认付款']]) {
    denied(observe(button(to)), first(observe(button(from)), [to]));
  }
  for (const unsafe of ['Password', 'Ｐａｓｓｗｏｒｄ', 'Delete account', '支付金额']) {
    denied(observe(field(unsafe)), first(observe(field('Username')), [unsafe]));
  }
  denied(observe(button('Add Payment')), first(observe(button('New Payment')), ['Add Payment']));
});

test('a duplicate, including a disabled original or exact + alias pair, blocks resolution', () => {
  const locator = first(observe(button()), ['Add Task']);
  const disabled = { ...button(), disabled: true, blocked: 'DISABLED', actions: [] };
  for (const pair of [[button(), button()], [button(), button('Add Task')], [disabled, button()],
    [button('Add Task'), button('Add Task')], [button(), button(' NEW   TASK ')]]) {
    const data = observe(...pair);
    denied(data, locator, 'ambiguous');
  }
  assert.throws(() => first(observe(button(), button())), /MULTIPLE_CONTROLS/);
});

test('role, type, supported action and target description are binding', () => {
  const locator = first(observe(button()));
  for (const change of [{ role: 'link' }, { type: 'submit' }, { actions: ['select'] },
    { actions: ['fill', 'invoke'] }, { description: 'Deletes all previous tasks' }]) {
    denied(observe({ ...button(), ...change }), locator);
  }
  denied(observe({ ...field(), type: 'email' }), first(observe(field())));
});

test('page, origin policy and other form fields prevent cross-context substitution', () => {
  const locator = first(observe(button(), field('客户甲'), priority));
  const page = observe(button(), field('客户甲'), priority);
  denied({ ...page, title: '另一业务' }, locator);
  denied({ ...page, allowedOrigins: ['http://127.0.0.1:18743'] }, locator);
  denied(observe(button(), field('客户乙'), priority), locator);
  denied(observe(button(), priority), locator);
  assert.throws(() => first({ ...observe(button()), title: '' }), /INSUFFICIENT_CONTEXT/);
});

test('disabled, read-only, hidden, blocked and unsupported controls fail closed at either step', () => {
  const locator = first(observe(field()));
  for (const change of [{ disabled: true }, { readonly: true }, { blocked: 'ORIGIN_DENIED' },
    { actions: [] }, { type: 'hidden' }, { type: 'file' }, { type: 'password' }]) {
    const data = observe({ ...field(), ...change });
    denied(data, locator);
    assert.throws(() => first(data), /UNAVAILABLE_CONTROL/);
  }
});

test('changed requirements, input limits or toggle state are not silently accepted', () => {
  const locator = first(observe(field()));
  for (const change of [{ required: false }, { maxLength: 3 }, { min: '1' }, { placeholder: 'Other' }])
    denied(observe({ ...field(), ...change }), locator);
  const check = { ...button('标记'), role: 'checkbox', type: 'checkbox', checked: false, required: false, readonly: false };
  denied(observe({ ...check, checked: true }), first(observe(check)));
});

test('option reordering preserves the mapping but a changed meaning or disabled option blocks it', () => {
  const locator = first(observe(priority));
  assert.doesNotMatch(JSON.stringify(locator), /OPTION_|紧急/);
  const changed = priority.options.map(o => ({ ...o, selected: o.value === 'OPTION_B' })).reverse();
  assert.equal(resolve(observe({ ...priority, options: changed }), locator).status, 'exact');
  for (const change of [{ label: '取消' }, { value: 'OPTION_A' }, { disabled: true }]) {
    const options = priority.options.map((o, i) => i === 1 ? { ...o, ...change } : o);
    denied(observe({ ...priority, options }), locator);
  }
});

test('malformed options and clipped field context cannot produce a usable reference', () => {
  const locator = first(observe(priority));
  const clipped = 'x'.repeat(160);
  for (const options of [null, {}, 'wrong', [null], [{ ...priority.options[0], label: clipped }]]) {
    const data = observe({ ...priority, options });
    denied(data, locator);
    assert.throws(() => first(data), /UNAVAILABLE_CONTROL/);
  }
  for (const key of ['description', 'placeholder', 'min', 'max', 'step']) {
    const data = observe({ ...field(), [key]: clipped });
    assert.throws(() => first(data), /UNAVAILABLE_CONTROL/);
  }
  assert.throws(() => first(observe(button(), field(clipped))), /INSUFFICIENT_CONTEXT/);
  assert.throws(() => first({ ...observe(button(), field('')), title: '' }), /INSUFFICIENT_CONTEXT/);
});

test('missing, truncated, stale, malformed and unlabelled evidence never yields a ref', () => {
  const original = observe(button());
  const locator = first(original);
  const repeated = observe(button(), field());
  repeated.controls[1].ref = repeated.controls[0].ref;
  for (const data of [undefined, null, {}, observe(), repeated, { ...original, truncated: true },
    observe({ ...button(), truncated: true }), { ...original, isError: true }, { ...original, allowedOrigins: [] }])
    denied(data, locator);
  assert.throws(() => learn(original, 'old-ref'), /UNKNOWN_REF/);
  assert.throws(() => first({ ...original, truncated: true }), /INCOMPLETE_OBSERVATION/);
  for (const name of ['', ' ', 'x'.repeat(160), 'New\u200bTask']) {
    assert.throws(() => first(observe(button(name))), /UNAVAILABLE_CONTROL/);
    assert.throws(() => first(original, [name]), /INVALID_ALIASES/);
  }
  for (const bad of [null, {}, { ...locator, version: 2 }, { ...locator, aliases: [1] }]) denied(original, bad);
});
