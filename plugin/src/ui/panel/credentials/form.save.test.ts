// Saving from the form: what goes into the draft and the request, what the form shows while it waits,
// and what each answer does, also one to a form that was left. Every value is made up.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { formRig, type FormRig } from '../../testing/credential-form-rig.ts'
import { credential, envCredential } from '../../testing/credentials.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, seen } from '../../testing/fake-surface.ts'

let page: ReturnType<typeof useFakeDocument>
let rig: FormRig
beforeEach(() => ((page = useFakeDocument()), (rig = formRig(page.document))))
afterEach(() => page.restore())

const ok = { ok: true, value: { id: 'c1' } }
const refusal = { ok: false, error: { code: 'invalid_input', message: 'Made-up refusal.' } }
const lost = () => Promise.reject(new Error('gone'))
const totpLogin = () => credential({ what: { kind: 'login', allowedOrigins: ['https://staging.example.com'], username: '', totp: true } })

test('Save writes a draft, sends the rest, and holds the form still until it is answered', async () => {
  rig.form.open(null)
  rig.fill()
  await rig.save()
  assert.equal(rig.calls.length, 1)
  const [name, input] = rig.calls[0]!
  assert.equal(name, 'credential.save')
  assert.deepEqual([input.id, input.draft.name, input.draft.workspaceId, typeof input.secretsId], [null, 'Staging login', 'ws-docs', 'string'])
  assert.equal(JSON.stringify(input).includes('made-up-password'), false, 'no secret goes with the request')
  assert.deepEqual(rig.drafts().map((fields) => Object.keys(fields)), [['kind', 'password']])
  assert.equal(off(rig.button('Saving…')), true)
  assert.deepEqual([rig.byId('name').readOnly, rig.byId('password').readOnly, rig.byId('addresses').readOnly], [true, true, true])
  rig.press('Saving…')
  rig.choose('kind', 'api_key')
  await rig.settle()
  assert.deepEqual([rig.calls.length, rig.radio('kind', 'login').checked], [1, true])
  await rig.answer(ok)
  assert.deepEqual([rig.told, seen(rig.root), rig.byId('password').value], [['saved Staging login'], false, ''])
})

test('a change with nothing secret writes no draft', async () => {
  rig.form.open(credential())
  rig.type('name', 'Renamed')
  await rig.save()
  assert.deepEqual([rig.calls[0]![1].id, rig.calls[0]![1].secretsId, rig.store.log], ['c1', null, []])
})

test('the draft holds what changed and nothing else', async () => {
  rig.form.open(totpLogin())
  rig.type('totp', 'MADE UPSE CRET AAAA')
  await rig.save()
  assert.deepEqual(Object.keys(rig.drafts()[0]), ['kind', 'totpSecret'])
  assert.equal(rig.drafts()[0].totpSecret === 'MADEUPSECRETAAAA', true, 'without its spaces')
})

test('an authenticator taken away is a null in the draft, and no longer has one', async () => {
  rig.form.open(totpLogin())
  rig.press('Remove')
  await rig.save()
  assert.deepEqual(rig.drafts(), [{ kind: 'login', totpSecret: null }])
  assert.equal(rig.calls[0]![1].draft.what.totp, false)
})

test('a new login takes the authenticator with its password', async () => {
  rig.form.open(null)
  rig.fill()
  rig.type('totp', 'MADEUPSECRETAAAA')
  await rig.save()
  assert.deepEqual(Object.keys(rig.drafts()[0]), ['kind', 'password', 'totpSecret'])
})

test('test settings send their changed and new values by trimmed name', async () => {
  rig.form.open(envCredential())
  rig.type(rig.cell(1, 'value'), 'made-up-changed')
  rig.press('Add setting')
  rig.type(rig.cell(3, 'name'), ' __proto__ ')
  rig.type(rig.cell(3, 'value'), 'made-up-new')
  await rig.save()
  assert.deepEqual(Object.keys(rig.drafts()[0].values), ['API_TOKEN', '__proto__'])
  assert.deepEqual(rig.calls[0]![1].draft.what.keys, ['API_URL', 'API_TOKEN', 'DB_NAME', '__proto__'])
})

test('a refused save keeps what was typed, masked, says why once, and takes its draft out', async () => {
  rig.form.open(null)
  rig.fill()
  rig.press('Show')
  await rig.save()
  await rig.answer(refusal)
  assert.deepEqual(rig.read('pk-refused'), ['Made-up refusal.'])
  assert.deepEqual(rig.said.filter((text) => text === 'Made-up refusal.'), ['Made-up refusal.'])
  assert.deepEqual([rig.byId('password').type, rig.byId('password').value === 'made-up-password', rig.byId('password').readOnly], ['password', true, false])
  assert.deepEqual([rig.drafts(), rig.told, off(rig.button('Save'))], [[], [], false])
})

test('a save that is not answered may have worked: other words, and the list is asked for', async () => {
  rig.form.open(null)
  rig.fill()
  await rig.save()
  await rig.answer(lost())
  assert.deepEqual(rig.read('pk-refused'), ["pasokon didn't answer, so this may not be saved. Save again to be sure."])
  assert.deepEqual([rig.told, rig.drafts()], [['stale'], []])
})

test('no room for a draft, or a store that fails, is said under the buttons', async () => {
  for (const [fail, words] of [
    [() => rig.store.fail('write'), "Orca couldn't store that. Nothing was saved."],
    [() => { for (let i = 0; i < 8; i++) rig.store.kept.set(`draft:${i}`, JSON.stringify({ v: 1, id: 'x', at: 1_000_000, fields: {} })) }, 'Try again in a moment.']
  ] as const) {
    rig = formRig(page.document)
    rig.form.open(null)
    rig.fill()
    fail()
    await rig.save()
    assert.deepEqual([rig.read('pk-refused'), rig.calls.length, off(rig.button('Save'))], [[words], 0, false])
  }
})

test('an answer to a form that was left changes nothing on show, and its draft is still dropped', async () => {
  for (const [answer, told] of [[refusal, ['left']], [ok, ['left']], [lost, ['left', 'stale']]] as const) {
    rig = formRig(page.document)
    rig.form.open(null)
    rig.fill()
    await rig.save()
    rig.press('Cancel')
    rig.form.open(null)
    rig.type('name', 'Another')
    await rig.answer(typeof answer === 'function' ? answer() : answer)
    assert.deepEqual([rig.told, rig.read('pk-refused'), rig.byId('name').value, off(rig.button('Save'))], [told, [], 'Another', false])
    if (answer !== ok) assert.equal(rig.drafts().length, 0)
  }
})

test('after draft_gone the form saves once more by itself', async () => {
  rig.form.open(null)
  rig.fill()
  await rig.save()
  await rig.answer({ ok: false, error: { code: 'draft_gone', message: 'Try again in a moment.' } })
  assert.equal(rig.calls.length, 2)
  assert.deepEqual(rig.drafts().map((fields) => Object.keys(fields)), [['kind', 'password']])
  await rig.answer(ok)
  assert.deepEqual(rig.told, ['saved Staging login'])
})

test('saving again after no answer saves into the one that was saved then', async () => {
  const taken = { ok: false, error: { code: 'credential_name_taken', message: 'Another credential already has that name.' } }
  rig.form.open(null)
  rig.fill()
  await rig.save()
  await rig.answer(lost())
  rig.listed.now = [credential({ what: { kind: 'login', allowedOrigins: ['https://staging.example.com'], username: '', totp: false } })]
  await rig.save()
  await rig.answer(taken)
  await rig.settle()
  assert.deepEqual(rig.calls.map((call) => call[1].id), [null, null, 'c1'])
  await rig.answer(ok)
  assert.deepEqual(rig.told, ['stale', 'saved Staging login'])
})

test('each form has new inputs for its secrets, so Undo has nothing of the last one', () => {
  rig.form.open(null)
  const first = rig.byId('password')
  rig.type('password', 'made-up-password')
  rig.press('Cancel')
  rig.form.open(credential())
  assert.deepEqual([rig.byId('password') === first, first.value === '', rig.byId('password').value === ''], [false, true, true])
  assert.equal(rig.byId('password').placeholder, 'Saved')
})
