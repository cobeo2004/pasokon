// The credential form: what each kind shows, what opening it fills, its scope and policy, its
// settings rows, and what it says is wrong. Every value is made up, and no assertion prints one.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { formRig, type FormRig } from '../../testing/credential-form-rig.ts'
import { credential, envCredential, keyCredential } from '../../testing/credentials.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, seen } from '../../testing/fake-surface.ts'

let page: ReturnType<typeof useFakeDocument>
let rig: FormRig
beforeEach(() => ((page = useFakeDocument()), (rig = formRig(page.document))))
afterEach(() => page.restore())

test('a new one opens as a login on its name, for this workspace, asking once', () => {
  assert.equal(seen(rig.root), false)
  rig.form.open(null)
  assert.equal(seen(rig.root), true)
  assert.deepEqual(rig.read('pk-part-heading'), ['New credential'])
  assert.equal(page.document.activeElement === rig.byId('name'), true)
  assert.deepEqual([rig.radio('kind', 'login').checked, rig.radio('scope', 'ws-docs').checked, rig.radio('policy', 'ask_per_session').checked], [true, true, true])
  for (const field of ['addresses', 'username', 'password', 'totp', 'notes']) assert.equal(seen(rig.byId(field)), true, field)
  for (const field of ['hosts', 'header', 'scheme', 'token']) assert.equal(seen(rig.byId(field)), false, field)
})

test('All workspaces takes away Always allow and says they always ask', () => {
  rig.form.open(null)
  const always = rig.radio('policy', 'auto_allow_workspace')
  rig.choose('policy', 'auto_allow_workspace')
  rig.choose('scope', '')
  assert.deepEqual([seen(always), rig.radio('policy', 'ask_per_session').checked], [false, true])
  assert.equal(rig.read('pk-cred-always-ask')[0], 'Credentials for all workspaces always ask you.')
  rig.choose('scope', 'ws-docs')
  assert.deepEqual([seen(always), always.checked, rig.read('pk-cred-always-ask')], [true, false, []])
})

test('without a workspace in focus a new one is for all workspaces', () => {
  rig = formRig(page.document, null)
  rig.form.open(null)
  assert.equal(rig.radio('scope', '').checked, true)
  assert.equal(seen(rig.radio('policy', 'auto_allow_workspace')), false)
})

test('another kind clears the secret fields, and only those', () => {
  rig.form.open(null)
  rig.type('name', 'Keys')
  rig.type('password', 'made-up-password')
  rig.choose('kind', 'api_key')
  assert.deepEqual([rig.byId('name').value, rig.byId('header').value, rig.byId('scheme').value], ['Keys', 'Authorization', 'Bearer'])
  rig.type('token', 'made-up-token')
  rig.choose('kind', 'login')
  assert.equal(rig.byId('password').value, '')
  rig.choose('kind', 'api_key')
  assert.equal(rig.byId('token').value, '')
})

test('editing shows the kind as text, fills what is not secret, and reads Saved', () => {
  rig.form.open(keyCredential({ notes: 'made-up note', policy: 'auto_allow_workspace' }))
  assert.deepEqual(rig.read('pk-part-heading'), ['Edit Payments key'])
  assert.equal(seen(rig.radio('kind', 'login')), false)
  assert.deepEqual(rig.read('pk-cred-kind'), ['API key'])
  assert.deepEqual([rig.byId('name').value, rig.byId('hosts').value, rig.byId('notes').value], ['Payments key', 'api.example.com\napi.example.com:8443', 'made-up note'])
  assert.deepEqual([rig.byId('token').value, rig.byId('token').placeholder], ['', 'Saved'])
  assert.equal(rig.radio('policy', 'auto_allow_workspace').checked, true)
  assert.equal(page.document.activeElement === rig.byId('name'), true)
})

test('editing one of another workspace offers that workspace by name, chosen', () => {
  rig.form.open(credential({ workspace: { id: 'ws-app', name: 'app' } }))
  assert.equal(rig.radio('scope', 'ws-app').checked, true)
  assert.equal(rig.radio('scope', 'ws-docs').checked, false)
})

test('the authenticator reads Saved and can be removed only where there is one', () => {
  rig.form.open(credential())
  assert.deepEqual([rig.byId('totp').placeholder, rig.button('Remove')], ['', undefined])
  rig.form.open(credential({ what: { kind: 'login', allowedOrigins: ['https://staging.example.com'], username: '', totp: true } }))
  assert.equal(rig.byId('totp').placeholder, 'Saved')
  rig.press('Remove')
  assert.equal(rig.byId('totp').readOnly, true)
})

test('test settings: one empty row when new, more by Add setting, fewer by Remove', () => {
  rig.form.open(null)
  rig.choose('kind', 'env_bundle')
  assert.equal(rig.rows().length, 1)
  rig.press('Add setting')
  assert.equal(rig.rows().length, 2)
  assert.equal(page.document.activeElement === rig.cell(1, 'name'), true)
  rig.type(rig.cell(0, 'name'), 'API_URL')
  assert.equal(rig.button('Remove', 0).getAttribute('aria-label'), 'Remove API_URL')
  assert.equal(rig.button('Show', 0).getAttribute('aria-label'), 'Show value of API_URL')
  rig.press('Remove', 0)
  assert.equal(rig.rows().length, 1)
  assert.equal(page.document.activeElement === rig.cell(0, 'name'), true)
  rig.press('Remove', 0)
  assert.deepEqual([rig.rows().length, page.document.activeElement === rig.button('Add setting')], [0, true])
})

test('only the row that began with a saved name has its value saved, and only under that name', async () => {
  rig.form.open(envCredential())
  const saved = () => rig.rows().map((_, i) => rig.cell(i, 'value').placeholder)
  assert.deepEqual(saved(), ['Saved', 'Saved', 'Saved'])
  rig.type(rig.cell(0, 'name'), 'OTHER')
  assert.equal(saved()[0], '')
  rig.type(rig.cell(0, 'name'), 'API_URL')
  assert.equal(saved()[0], 'Saved')
  // Its own row renamed, another takes the name: the worker would keep the old value under it.
  rig.type(rig.cell(0, 'name'), 'OTHER')
  rig.type(rig.cell(1, 'name'), 'API_URL')
  rig.press('Add setting')
  rig.type(rig.cell(3, 'name'), 'API_TOKEN')
  assert.deepEqual(saved(), ['', '', 'Saved', ''])
  await rig.save()
  assert.equal(rig.calls.length, 0)
  assert.deepEqual(rig.problems(), ['Enter a value.', 'Enter a value.', 'Enter a value.'])
})

test('a removed row’s name in a new row needs a value too', async () => {
  rig.form.open(envCredential())
  rig.press('Remove', 0)
  rig.press('Add setting')
  rig.type(rig.cell(2, 'name'), 'API_URL')
  await rig.save()
  assert.deepEqual([rig.calls.length, rig.problems()], [0, ['Enter a value.']])
})

test('each wrong field says so, and the first of them gets the focus', async () => {
  rig.form.open(null)
  rig.type('username', 'u'.repeat(257))
  await rig.save()
  assert.deepEqual(rig.problems(), ['Give it a name.', 'Enter at least one address.', 'Use at most 256 characters.', 'Enter the password.'])
  assert.equal(page.document.activeElement === rig.byId('name'), true)
  rig.type('name', 'Staging')
  await rig.save()
  assert.equal(page.document.activeElement === rig.byId('addresses'), true)
  assert.equal(rig.byId('addresses').getAttribute('aria-invalid'), 'true')
  assert.deepEqual([rig.calls.length, rig.drafts().length], [0, 0])
})

test('too much altogether is said above the buttons, and the first secret field has the focus', async () => {
  rig.form.open(null)
  rig.fill()
  rig.type('password', 'p'.repeat(40_000))
  await rig.save()
  assert.deepEqual(rig.read('pk-cred-total'), ['That is too much to store in one credential.'])
  assert.equal(page.document.activeElement === rig.byId('password'), true)
})

test('a Snapshot never changes what was typed', () => {
  rig.form.open(null)
  rig.fill()
  rig.store.kept.clear()
  Object.assign(rig.surface.store, { snapshot: { ...rig.surface.store.snapshot!, focused: null } })
  rig.form.update([], 'ok')
  assert.equal(rig.byId('name').value, 'Staging login')
  assert.equal(rig.radio('scope', 'ws-docs').checked, true)
})

test('Escape and Cancel leave, and leaving empties every secret field', () => {
  for (const leave of [() => rig.byId('name').dispatch('keydown', { key: 'Escape' }), () => rig.press('Cancel')]) {
    rig.form.open(null)
    rig.fill()
    const password = rig.byId('password')
    leave()
    assert.deepEqual([rig.told.pop(), seen(rig.root), password.value, rig.byId('password').value], ['left', false, '', ''])
  }
})

test('Enter saves from a field, not from a textarea or a button', async () => {
  rig.form.open(null)
  rig.fill()
  for (const from of [rig.byId('addresses'), rig.byId('notes'), rig.button('Cancel')]) {
    assert.equal(from.dispatch('keydown', { key: 'Enter' }).defaultPrevented, false)
  }
  rig.byId('name').dispatch('keydown', { key: 'Enter', isComposing: true })
  await rig.settle()
  assert.equal(rig.calls.length, 0)
  assert.equal(rig.byId('name').dispatch('keydown', { key: 'Enter' }).defaultPrevented, true)
  await rig.settle()
  assert.equal(rig.calls.length, 1)
})

test('without contact Cancel, Escape and Hide work, and every other button is off', () => {
  rig.form.open(envCredential())
  rig.type(rig.cell(0, 'value'), 'made-up-value')
  Object.assign(rig.surface.store, { lost: true })
  rig.form.update(null, 'ok')
  for (const label of ['Save', 'Add setting', 'Remove', 'Show']) assert.equal(off(rig.button(label)), true, label)
  assert.equal(off(rig.button('Cancel')), false)
  rig.press('Cancel')
  assert.deepEqual(rig.told, ['left'])
})

test('one that is gone from the list says so: Save off, Cancel on', async () => {
  rig.form.open(credential())
  rig.type('password', 'made-up-password')
  rig.form.update([], 'ok')
  rig.form.update([], 'ok')
  assert.deepEqual(rig.read('pk-refused'), ["That credential isn't there any more."])
  assert.deepEqual(rig.said, ["That credential isn't there any more."])
  assert.deepEqual([off(rig.button('Save')), off(rig.button('Cancel'))], [true, false])
  await rig.save()
  assert.equal(rig.calls.length, 0)
})
