// A card that ends by itself, contact lost, and where the focus is left.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { done } from '../../core/result.ts'
import { approvalRig } from '../../testing/approval-rig.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { withClass } from '../../testing/fake-surface.ts'
import { approval, humanLease, space } from '../../testing/snapshots.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const a = approval({ id: 'a', askedAt: 100 })
const b = approval({ id: 'b', askedAt: 200, spaceId: 'docs', credential: { id: 'c2', name: 'Payments key', kind: 'api_key' } })
const focused = () => fake.document.activeElement

test('one that ends by itself says why for 4 s, with no buttons, and then nothing is left', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  it.see([])
  assert.equal(it.text('pk-approval-ended'), 'That question has ended.')
  assert.equal(it.on().length, 0)
  assert.equal(it.root.getAttribute('aria-labelledby'), null)
  assert.deepEqual(it.said.slice(1), ['That question has ended.'])
  await it.clock.advance(3_999)
  assert.equal(it.seen(), true)
  await it.clock.advance(1)
  assert.equal(it.seen(), false)
})

test('and says that the person took control', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  it.see([], { lease: humanLease() })
  assert.equal(it.text('pk-approval-ended'), 'You took control, so that question has ended.')
})

test('the next one is on show at once, under the line, and both are said together', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a, b])
  it.see([b])
  assert.equal(it.text('pk-approval-ended'), 'That question has ended.')
  assert.equal(it.title().textContent, 'An agent on Docs box asks to use a credential')
  assert.deepEqual(it.said.slice(1), ['That question has ended. An agent on Docs box asks to use Payments key'])
})

test('with contact lost all is off, and what went meanwhile is not spoken of', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  it.see([a], { lost: true })
  assert.deepEqual(it.on(), [])
  assert.equal(it.text('pk-approval-why'), 'Lost contact')
  it.see([])
  assert.equal(it.seen(), false)
})

test('an answer that comes after the approval has gone ends it without a word', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a, b])
  it.press('Allow once')
  it.see([b])
  assert.equal(it.text('pk-approval-ended'), null)
  assert.ok(it.button('Allowing…'), 'still the one answered')
  await it.answer(done(null))
  assert.equal(it.title().textContent, 'An agent on Docs box asks to use a credential')
  assert.equal(it.text('pk-approval-ended'), null)
})

test('a focus in the card goes to the next card’s title, and never to a button', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a, b])
  it.press('Allow once')
  await it.answer(done(null))
  assert.equal(focused() === it.title(), true)
  assert.equal(it.rested(), 0)
})

test('and with no card to come, where the page rests it', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  it.button('Deny').focus()
  it.see([])
  assert.equal(it.rested(), 1)
})

test('a focus elsewhere stays there through all of it', async () => {
  const it = approvalRig(fake.document)
  const field = fake.document.createElement('input')
  fake.document.body.append(field)
  field.focus()
  await it.ready([a, b])
  it.see([b])
  it.see([])
  assert.equal(focused() === field, true)
  assert.equal(it.rested(), 0)
})

test('a focus on a button that goes from the same card goes to its title', async () => {
  const it = approvalRig(fake.document)
  await it.ready([approval({ target: { kind: 'command', text: 'x'.repeat(201) } })])
  it.press('Show all')
  assert.equal(focused() === it.title(), true)
})

test('the sidebar has a button for a computer that is not on show, and the card stays', async () => {
  const it = approvalRig(fake.document, { sidebar: true })
  it.onShow.space = space('docs')
  await it.ready([a])
  it.press('Show Build box')
  assert.deepEqual(it.asked, ['app'])
  it.onShow.space = space('app')
  it.see([a])
  assert.equal(withClass(it.root, 'pk-approval-show').length, 0)
  assert.equal(focused() === it.title(), true)
})

test('and the tab has none, nor has a computer that is not known', async () => {
  const tab = approvalRig(fake.document)
  await tab.ready([a])
  assert.equal(withClass(tab.root, 'pk-approval-show').length, 0)
  const panel = approvalRig(fake.document, { sidebar: true })
  await panel.ready([approval({ spaceId: 'gone' })])
  assert.equal(withClass(panel.root, 'pk-approval-show').length, 0)
})
