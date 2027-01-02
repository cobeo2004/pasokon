// The Credentials view in the sidebar: when its button is there, what opening it hides, when the list
// is asked for, where the focus goes, and that it and logs are never open together.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { credentialsPage, listOf, refusal, vault } from '../../testing/credentials-page.ts'
import { credential, keyCredential } from '../../testing/credentials.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, press, seen } from '../../testing/fake-surface.ts'
import { space } from '../../testing/snapshots.ts'

let page: ReturnType<typeof useFakeDocument>
beforeEach(() => (page = useFakeDocument()))
afterEach(() => page.restore())

test('with no vault there is nothing of it, and New computer is as before', async () => {
  const on = await credentialsPage(page.document, { vault: null })
  assert.equal(seen(on.opener()), false)
  assert.equal(seen(on.button('New computer')), true)
})

test('the button is beside New computer, also while nothing can be made', async () => {
  const on = await credentialsPage(page.document, { health: { state: 'blocked', checks: [] } })
  assert.equal(seen(on.opener()), true)
  assert.equal(on.button('New computer') === undefined, true)
})

test('it is hidden while New computer’s form is open', async () => {
  const on = await credentialsPage(page.document)
  press(on.button('New computer'))
  assert.equal(seen(on.opener()), false)
  press(on.button('Cancel', on.part('pk-new')))
  assert.equal(seen(on.opener()), true)
})

test('opening it takes the computers’ place, focuses its heading and asks for the list', async () => {
  const on = await credentialsPage(page.document, { spaces: [space('s1')] })
  press(on.opener())
  assert.equal(on.focused().textContent, 'Credentials')
  assert.deepEqual(on.sent('credential.list').length, 1)
  assert.deepEqual([seen(on.opener()), on.part('pk-computers'), on.part('pk-new'), on.part('pk-fixes')], [false, undefined, undefined, undefined])
  assert.equal(on.part('pk-credentials-note').textContent, 'Loading…')
  assert.equal(on.part('pk-muted') !== undefined, true)
})

test('the list shows in its groups, and an empty one says so', async () => {
  const on = await credentialsPage(page.document)
  await on.open(credential(), keyCredential({ workspace: null }))
  assert.deepEqual(on.titles(), ['This workspace', 'All workspaces'])
  assert.deepEqual(on.rowNames(), ['Staging login', 'Payments key'])
  press(on.button('Close', on.view()))
  assert.equal(on.part('pk-credentials'), undefined)
  await on.open()
  assert.equal(on.part('pk-credentials-note').textContent, 'No credentials yet.')
})

test('the development line is there while pasokon is loaded for development', async () => {
  const on = await credentialsPage(page.document)
  await on.open()
  const text = on.view().textContent
  assert.equal(text.includes('Agents never see passwords or keys. Programs on the computer can read test settings.'), true)
  assert.equal(text.includes('Use made-up values for now.'), true)
})

test('Close gives the focus back to the button that opened it', async () => {
  const on = await credentialsPage(page.document)
  await on.open(credential())
  press(on.button('Close', on.view()))
  assert.equal(on.focused() === on.opener(), true)
})

test('a changed rev asks again, and only the latest answer counts', async () => {
  const on = await credentialsPage(page.document)
  press(on.opener())
  await on.next({ vault: vault({ rev: 2 }) })
  assert.equal(on.sent('credential.list').length, 2)
  await on.next({ vault: vault({ rev: 2 }) })
  assert.equal(on.sent('credential.list').length, 2)
  await on.answer(listOf(keyCredential()), 1)
  await on.answer(listOf(credential()))
  assert.deepEqual(on.rowNames(), ['Payments key'])
})

test('a store that has started is asked again', async () => {
  const on = await credentialsPage(page.document, { vault: vault({ state: 'starting' }) })
  press(on.opener())
  await on.answer(listOf())
  assert.equal(on.part('pk-credentials-note').textContent, 'Loading…')
  await on.next({ vault: vault({ state: 'ok' }) })
  assert.equal(on.sent('credential.list').length, 2)
})

test('not_ready while the store is starting is Loading…, not a refusal', async () => {
  const on = await credentialsPage(page.document, { vault: vault({ state: 'starting' }) })
  press(on.opener())
  await on.answer({ ok: false, error: { code: 'not_ready', message: 'Made-up not ready.', details: [], output: false } })
  assert.deepEqual([on.part('pk-refused'), on.said(), on.part('pk-credentials-note').textContent], [undefined, '', 'Loading…'])
  await on.next({ vault: vault() })
  await on.answer(listOf(credential()))
  assert.deepEqual(on.rowNames(), ['Staging login'])
})

test('an unavailable store says credentials are off, with no New credential', async () => {
  const on = await credentialsPage(page.document, { vault: vault({ state: 'unavailable' }) })
  press(on.opener())
  assert.equal(on.part('pk-credentials-note').textContent, "Orca can't store secrets safely on this Mac, so credentials are off.")
  assert.equal(on.button('New credential', on.view()) === undefined, true)
})

test('a refused or unanswered list says why and offers Try again', async () => {
  const on = await credentialsPage(page.document)
  press(on.opener())
  await on.answer(refusal('Made-up refusal.'))
  assert.deepEqual([on.part('pk-refused').textContent, on.said()], ['Made-up refusal.', 'Made-up refusal.'])
  press(on.button('Try again', on.view()))
  await on.answer(Promise.reject(new Error('gone')))
  assert.equal(on.part('pk-refused').textContent, "pasokon didn't answer. Try again.")
  press(on.button('Try again', on.view()))
  await on.answer(listOf(credential()))
  assert.deepEqual([on.part('pk-refused'), on.rowNames(), on.focused().textContent], [undefined, ['Staging login'], 'Credentials'])
})

test('a refresh that is refused keeps the rows under the message', async () => {
  const on = await credentialsPage(page.document)
  await on.open(credential())
  await on.next({ vault: vault({ rev: 2 }) })
  await on.answer(refusal('Made-up refusal.'))
  assert.deepEqual([on.rowNames(), on.part('pk-refused').textContent], [['Staging login'], 'Made-up refusal.'])
})

test('without contact the buttons are off and Close is on; contact back asks again', async () => {
  const on = await credentialsPage(page.document, { spaces: [space('s1')] })
  await on.open(credential())
  on.offline(true)
  await on.clock.advance(5_000)
  assert.deepEqual([off(on.named('Edit Staging login')!), off(on.button('New credential', on.view())), off(on.button('Close', on.view()))], [true, true, false])
  on.offline(false)
  await on.clock.advance(30_000)
  assert.equal(on.sent('credential.list').length > 1, true)
})

test('a row that goes gives the focus to the heading; one that stays keeps it', async () => {
  const on = await credentialsPage(page.document)
  await on.open(credential(), keyCredential())
  on.named('Edit Payments key')!.focus()
  await on.next({ vault: vault({ rev: 2 }) })
  await on.answer(listOf(keyCredential({ workspace: { id: 'ws-docs', name: 'docs' } }), credential()))
  assert.equal(on.focused() === on.named('Edit Payments key'), true)
  await on.next({ vault: vault({ rev: 3 }) })
  await on.answer(listOf(credential()))
  assert.equal(on.focused().textContent, 'Credentials')
})

test('a vault that goes closes the view', async () => {
  const on = await credentialsPage(page.document)
  await on.open(credential())
  await on.next({ vault: null })
  assert.deepEqual([on.part('pk-credentials'), seen(on.opener()), seen(on.button('New computer'))], [undefined, false, true])
})

test('New credential and Edit open the form in the list’s place; Cancel goes back to them', async () => {
  const on = await credentialsPage(page.document)
  await on.open(credential())
  for (const [opener, heading] of [['New credential', 'New credential'], ['Edit Staging login', 'Edit Staging login']] as const) {
    press(opener === 'New credential' ? on.button(opener, on.view()) : on.named(opener)!)
    assert.deepEqual([on.rowNames(), on.titles(), on.button('Close', on.view())], [[], [heading], undefined])
    press(on.button('Cancel', on.view()))
    assert.equal(on.focused() === (opener === 'New credential' ? on.button(opener, on.view()) : on.named(opener)), true, opener)
  }
})

test('a saved form closes, asks for the list, focuses the heading and says so', async () => {
  const on = await credentialsPage(page.document)
  await on.open(credential())
  press(on.named('Edit Staging login')!)
  press(on.button('Save', on.view()))
  await on.answer(listOf(credential()))
  await on.answer({ ok: true, value: { id: 'c1' } })
  assert.deepEqual([on.sent('credential.list').length, on.focused().textContent, on.said()], [3, 'Credentials', 'Staging login saved'])
})

test('one being edited that goes from the list says so', async () => {
  const on = await credentialsPage(page.document)
  await on.open(credential())
  press(on.named('Edit Staging login')!)
  await on.next({ vault: vault({ rev: 2 }) })
  await on.answer(listOf())
  assert.equal(on.part('pk-refused').textContent, "That credential isn't there any more.")
  assert.equal(off(on.button('Save', on.view())), true)
})

test('logs and the view are never open together', async () => {
  const on = await credentialsPage(page.document, { spaces: [space('s1')] })
  const openLogs = () => (press(on.button('More')), press(on.button('Logs')))
  openLogs()
  assert.equal(on.part('pk-logs') !== undefined, true)
  press(on.opener())
  assert.deepEqual([on.part('pk-logs'), on.part('pk-credentials') !== undefined], [undefined, true])
  press(on.button('New credential', on.view()))
  const password = on.field('pk-cred-password')
  password.value = 'made-up-password'
  openLogs()
  assert.deepEqual([on.part('pk-credentials'), on.part('pk-logs') !== undefined, password.value], [undefined, true, ''])
})

test('a store that was unavailable and is ok again is asked, though its rev is the same', async () => {
  const on = await credentialsPage(page.document, { vault: vault({ state: 'starting' }) })
  press(on.opener())
  await on.answer({ ok: false, error: { code: 'not_ready', message: 'Made-up not ready.', details: [], output: false } })
  await on.next({ vault: vault({ state: 'unavailable' }) })
  await on.next({ vault: vault() })
  assert.equal(on.sent('credential.list').length, 2)
  await on.answer(listOf(credential()))
  assert.deepEqual(on.rowNames(), ['Staging login'])
})
