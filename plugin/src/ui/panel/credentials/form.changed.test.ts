// A form over a credential that another window changed, or over a store that is not ready.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Credential } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { credentialsPage, listOf, refusal, vault, type CredentialsPage } from '../../testing/credentials-page.ts'
import { credential } from '../../testing/credentials.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, press, seen, withClass } from '../../testing/fake-surface.ts'
import { unchanged } from './save.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const CHANGED = 'This credential was changed somewhere else. Close this and open it again.'
const held = credential()

async function editing(over: Partial<Credential> = {}) {
  const on = await credentialsPage(fake.document)
  await on.open(credential(over))
  press(on.named('Edit Staging login')!)
  await on.clock.advance(0)
  return on
}
const said = (on: CredentialsPage) => on.said()
const line = (on: CredentialsPage) => withClass(on.view(), 'pk-refused').map((node) => node.textContent).join('')
const save = (on: CredentialsPage) => on.view().all((node) => node.tagName === 'button' && /^Sav/.test(node.textContent) && seen(node))[0]!
const cancel = (on: CredentialsPage) => on.button('Cancel', on.view())
const name = (on: CredentialsPage) => on.field('pk-cred-name')

/** The list as another window left it. `ahead`: requests that still wait for an answer before it. */
async function arrives(on: CredentialsPage, next: Credential, rev: number, ahead = 0) {
  await on.next({ vault: vault({ rev }) })
  await on.answer(listOf(next), ahead)
}

test('each thing a person set counts as a change, and when it was last used does not', () => {
  const changes: Partial<Credential>[] = [
    { name: 'Other' },
    { notes: 'made-up note' },
    { workspace: null },
    { workspace: { id: 'ws-web', name: 'web' } },
    { policy: 'auto_allow_workspace' },
    { what: { kind: 'login', allowedOrigins: ['https://other.example.com'], username: 'made-up-user', totp: false } },
    { what: { kind: 'login', allowedOrigins: ['https://staging.example.com'], username: 'made-up-other', totp: false } },
    { what: { kind: 'login', allowedOrigins: ['https://staging.example.com'], username: 'made-up-user', totp: true } },
    { what: { kind: 'env_bundle', keys: ['API_URL'] } }
  ]
  for (const change of changes) assert.equal(unchanged(credential(change), held), false, Object.keys(change).join())
  assert.equal(unchanged(credential(), held), true)
  assert.equal(unchanged(credential({ lastUsed: { at: 1, target: 'https://staging.example.com' } }), held), true)
  assert.equal(unchanged(credential({ workspace: { id: 'ws-docs', name: 'renamed' } }), held), true, 'the same workspace')
})

test('the form says so once, and Save is off while Cancel stays on', async () => {
  const on = await editing()
  await arrives(on, credential({ policy: 'auto_allow_workspace' }), 2)
  assert.equal(line(on), CHANGED)
  assert.equal(said(on), CHANGED)
  assert.equal(off(save(on)), true)
  assert.equal(off(cancel(on)), false)
  press(save(on))
  name(on).dispatch('keydown', { key: 'Enter' })
  await on.clock.advance(0)
  assert.deepEqual(on.sent('credential.save'), [])
  on.part('pk-news').textContent = ''
  await arrives(on, credential({ policy: 'auto_allow_workspace' }), 3)
  assert.equal(said(on), '')
})

test('a list that differs in nothing a person set changes nothing', async () => {
  const on = await editing()
  await arrives(on, credential({ lastUsed: { at: 5, target: 'made-up-target' } }), 2)
  assert.equal(line(on), '')
  assert.equal(off(save(on)), false)
})

test('our own save is no change: not while it waits, nor once it went unanswered', async () => {
  const on = await editing()
  name(on).value = 'Renamed'
  press(save(on))
  await on.answer(listOf(credential()))
  await arrives(on, credential({ name: 'Renamed' }), 2, 1)
  assert.equal(line(on), '', 'while it waits')
  await on.answer(Promise.reject(new Error('made-up timeout')))
  await on.answer(listOf(credential({ name: 'Renamed' })))
  assert.equal(line(on).includes(CHANGED), false, 'unanswered, and the list holds what was sent')
  await arrives(on, credential({ name: 'A third' }), 3)
  assert.equal(line(on), CHANGED)
})

test('after a refused save, what was sent is somebody else’s change if it turns up', async () => {
  const on = await editing()
  name(on).value = 'Renamed'
  press(save(on))
  await on.answer(listOf(credential()))
  await on.answer(fail('backend_failed', 'The desktop did not answer.'))
  await arrives(on, credential({ name: 'Renamed' }), 2)
  assert.equal(line(on), CHANGED)
})

test('the next form starts clean', async () => {
  const on = await editing()
  await arrives(on, credential({ notes: 'made-up' }), 2)
  press(cancel(on))
  press(on.named('Edit Staging login')!)
  assert.equal(line(on), '')
  assert.equal(off(save(on)), false)
})

test('while the store is not ready, a saved value is not shown and nothing is saved', async () => {
  for (const [state, sentence] of [
    ['starting', 'Loading…'],
    ['unavailable', "Orca can't store secrets safely on this Mac, so credentials are off."]
  ] as const) {
    const on = await editing()
    name(on).value = 'made-up half'
    await on.next({ vault: vault({ state }) })
    assert.equal(line(on), sentence)
    assert.equal(off(save(on)), true)
    assert.equal(off(on.named('Show password')!), true)
    assert.equal(name(on).value === 'made-up half', true, 'what was typed stays')
    const password = on.field('pk-cred-password')
    password.value = 'made-up-typed'
    password.dispatch('input')
    assert.equal(off(on.named('Show password')!), false, 'what was typed can be looked at')
    await on.next({ vault: vault({ state: 'ok' }) })
    assert.equal(line(on), '')
    assert.equal(off(save(on)), false)
    press(cancel(on))
    press(on.button('Close', on.view()))
    fake.document.body.replaceChildren()
  }
})

test('a new form opened while the store starts has Save off from the first', async () => {
  const on = await credentialsPage(fake.document, { vault: vault({ state: 'starting' }) })
  press(on.opener())
  press(on.button('New credential', on.view()))
  assert.equal(off(save(on)), true)
  assert.equal(line(on), 'Loading…')
})

test('the delete question is withdrawn when the name changes', async () => {
  const on = await credentialsPage(fake.document)
  await on.open(held)
  press(on.named('Delete Staging login…')!)
  assert.equal(on.part('pk-confirm').textContent.includes('Delete Staging login?'), true)
  await arrives(on, credential({ name: 'Renamed' }), 2)
  assert.equal(on.part('pk-confirm'), undefined)
  assert.deepEqual(on.sent('credential.delete'), [])
})

test('a save looks at what is saved now, though the list on show is older or was refused', async () => {
  const there = credential({ policy: 'auto_allow_workspace' })
  for (const [answer, sentence] of [
    [listOf(there), CHANGED],
    [listOf(), "That credential isn't there any more."],
    [refusal('made-up refusal'), "pasokon didn't answer. Try again."]
  ] as const) {
    const on = await editing()
    name(on).value = 'made-up half'
    press(save(on))
    await on.answer(answer)
    assert.deepEqual(on.sent('credential.save'), [])
    assert.equal(line(on), sentence)
    assert.equal(name(on).value === 'made-up half', true, 'what was typed stays')
    press(cancel(on))
    press(on.button('Close', on.view()))
    fake.document.body.replaceChildren()
  }
})
