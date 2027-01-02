// The approvals for this session in the Credentials view, and Revoke all.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { done, fail } from '../../core/result.ts'
import { credentialsPage, vault, type CredentialsPage } from '../../testing/credentials-page.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, press, seen, withClass } from '../../testing/fake-surface.ts'
import { credential } from '../../testing/credentials.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

async function open(grants: number) {
  const on = await credentialsPage(fake.document, { vault: vault({ grants }) })
  await on.open(credential())
  return on
}
const line = (on: CredentialsPage) => withClass(on.body, 'pk-grants-text')[0]?.textContent ?? null
const revoke = (on: CredentialsPage) => on.button('Revoke all')
const heading = (on: CredentialsPage) => on.view().all((node) => node.id === 'pk-credentials-title')[0]!

test('with no approval in force nothing is said of them', async () => {
  const on = await open(0)
  assert.deepEqual([line(on), revoke(on)], [null, undefined])
})

test('how many are in force is said above the groups', async () => {
  const on = await open(1)
  assert.equal(line(on), '1 approval for this session is in force.')
  await on.next({ vault: vault({ grants: 3 }) })
  assert.equal(line(on), '3 approvals for this session are in force.')
  const order = on.part('pk-credentials-list').children.map((node) => node.className.split(' ')[0])
  assert.equal(order.indexOf('pk-grants') < order.indexOf('pk-credential-groups'), true)
})

test('Revoke all asks the worker at once; when none is left it is said and the heading takes the focus', async () => {
  const on = await open(2)
  press(revoke(on))
  await on.clock.advance(0)
  assert.deepEqual(on.sent('credential.revoke'), [undefined])
  const button = on.button('Revoking…')
  assert.equal(off(button), true)
  await on.next({ vault: vault({ grants: 0 }) })
  await on.answer(done(null))
  assert.equal(on.said(), 'Approvals revoked')
  assert.equal(on.focused() === heading(on), true)
  assert.equal(line(on), null)
})

test('and when the Snapshot comes after the answer', async () => {
  const on = await open(2)
  press(revoke(on))
  await on.answer(done(null))
  assert.notEqual(on.said(), 'Approvals revoked', 'they are still in force')
  await on.next({ vault: vault({ grants: 0 }) })
  assert.equal(on.said(), 'Approvals revoked')
  assert.equal(on.focused() === heading(on), true)
})

test('a focus that went elsewhere meanwhile stays there', async () => {
  const on = await open(2)
  press(revoke(on))
  const add = on.button('New credential', on.view())
  add.focus()
  await on.answer(done(null))
  await on.next({ vault: vault({ grants: 0 }) })
  assert.equal(on.focused() === add, true)
})

test('a refusal is shown and said, and one not answered says so', async () => {
  const on = await open(2)
  press(revoke(on))
  await on.answer(fail('backend_failed', 'The desktop did not answer.'))
  assert.equal(withClass(on.body, 'pk-grants-error')[0]!.textContent, 'The desktop did not answer.')
  assert.equal(on.said(), 'The desktop did not answer.')
  assert.equal(off(revoke(on)), false)
  press(revoke(on))
  await on.answer(Promise.reject(new Error('made-up timeout')))
  assert.equal(on.said(), "pasokon didn't answer. Try again.")
})

test('with contact lost Revoke all is off', async () => {
  const on = await open(2)
  on.offline(true)
  await on.clock.advance(12_000)
  assert.equal(off(revoke(on)), true)
  press(revoke(on))
  assert.deepEqual(on.sent('credential.revoke'), [])
  assert.equal(seen(revoke(on)), true)
})

test('a late zero, long after the answer, is not called revoked', async () => {
  const on = await open(2)
  press(revoke(on))
  await on.answer(done(null))
  await on.clock.advance(11_000)
  await on.next({ vault: vault({ grants: 0 }) })
  assert.notEqual(on.said(), 'Approvals revoked')
})
