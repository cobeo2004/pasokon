// The approval card in the sidebar: above everything, for any computer, changing nothing under it.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { done } from '../core/result.ts'
import { useFakeDocument, type FakeElement } from '../testing/fake-dom.ts'
import { press, seen, withClass } from '../testing/fake-surface.ts'
import { panelPage } from '../testing/panel-page.ts'
import { approval, askingLease, snapshot, space, vault } from '../testing/snapshots.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const spaces = [space('app', { name: 'Build box' }), space('docs', { name: 'Docs box' })]
const focused = { id: 'ws', name: 'ws', local: true }
/** Waits for longer than any test runs. */
const asked = (over: Parameters<typeof approval>[0] = {}) => approval({ expiresAt: Date.now() + 600_000, ...over })

const start = (approvals = [asked()], list = spaces) =>
  panelPage(fake.document, snapshot(1, { spaces: list, focused, vault: vault({ approvals }) }))

const card = () => fake.document.body.all((node) => node.className === 'pk-approval')[0]!

test('with no vault the sidebar is as before', async () => {
  const page = await panelPage(fake.document, snapshot(1, { spaces, focused }))
  assert.equal(seen(card()), false)
  assert.equal(page.part('pk-news').textContent, '')
})

test('the card stands above everything, the needs-you row too, and its words are the sidebar’s news', async () => {
  const page = await start([asked()], [space('app', { name: 'Build box' }), space('docs', { name: 'Docs box', lease: askingLease() })])
  const main = card().parent!
  const at = (name: string) => main.children.findIndex((node) => node.className.split(' ').includes(name))
  assert.equal(at('pk-approval') >= 0 && at('pk-approval') < at('pk-needs'), true)
  assert.deepEqual(main.children.slice(0, at('pk-approval')).filter((node) => !node.className.includes('pk-sr')), [])
  assert.equal(page.part('pk-news').textContent, 'An agent on Build box asks to use Staging login')
})

test('a card for a computer not on show has a button that shows it and leaves the card', async () => {
  const page = await start([asked({ spaceId: 'docs' })])
  page.pick('app')
  await page.clock.advance(1_000)
  press(page.button('Show Docs box'))
  await page.clock.advance(0)
  assert.equal(page.shown(), 'Docs box')
  assert.equal(seen(card()), true)
  assert.equal(page.button('Show Docs box'), undefined)
  assert.equal(fake.document.activeElement === (withClass(card(), 'pk-approval-title')[0] as FakeElement), true)
})

test('an answer goes with the page key and names the approval', async () => {
  const page = await start()
  await page.clock.advance(1_000)
  press(page.button('Allow once'))
  await page.clock.advance(0)
  assert.deepEqual(page.calls.filter(([name]) => name === 'credential.answer'), [['credential.answer', { approvalId: 'a1', answer: 'once' }]])
  assert.equal(page.keyed.includes('credential.answer'), true)
  await page.answer(done(null), page.calls.length - 1)
})

test('a form half filled in stays as it is while a card comes and goes', async () => {
  const page = await start([])
  press(page.button('Credentials'))
  await page.answer({ ok: true, value: { credentials: [] } })
  press(page.button('New credential'))
  const name = page.field('pk-cred-name')
  name.value = 'made-up half'
  name.focus()
  await page.next({ vault: vault({ approvals: [asked()] }) })
  assert.equal(seen(card()), true)
  assert.equal(page.field('pk-cred-name') === name && name.value === 'made-up half' && seen(name), true)
  assert.equal(fake.document.activeElement === name, true, 'typing goes on where it was')
  await page.next({ vault: vault() })
  assert.equal(page.field('pk-cred-name') === name && name.value === 'made-up half' && seen(name), true)
})
