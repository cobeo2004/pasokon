// No press that was meant for something else answers a question.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { done } from '../../core/result.ts'
import { approvalRig, FIRST_MS } from '../../testing/approval-rig.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { approval } from '../../testing/snapshots.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const a = approval({ id: 'a', askedAt: 100 })
const b = approval({ id: 'b', askedAt: 200 })
const ALL = ['Deny', 'Allow once', 'Allow for this session']

test('no press that begins in the first second answers, by pointer or by key', async () => {
  const it = approvalRig(fake.document)
  it.see([a])
  assert.equal(FIRST_MS, 1_000)
  await it.clock.advance(999)
  for (const label of ALL) {
    it.click(label)
    it.button(label).dispatch('keydown', { key: 'Enter' })
    it.button(label).dispatch('click', { detail: 0 })
    it.button(label).dispatch('keydown', { key: ' ' })
    it.button(label).dispatch('click', { detail: 0 })
  }
  assert.deepEqual(it.sent(), [])
  await it.clock.advance(1)
  it.click('Allow once')
  assert.deepEqual(it.sent(), [{ approvalId: 'a', answer: 'once' }])
})

test('nor on the next one in the row, which comes to the same place', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a, b])
  it.click('Allow once')
  await it.answer(done(null))
  it.click('Allow once')
  it.press('Allow once')
  assert.equal(it.sent().length, 1)
  await it.later()
  it.click('Allow once')
  assert.deepEqual(it.sent().map((sent) => sent.approvalId), ['a', 'b'])
})

test('a press that began in the first second stays nothing however late it is let go', async () => {
  const it = approvalRig(fake.document)
  it.see([a])
  const button = it.button('Allow once')
  button.dispatch('pointerdown')
  await it.clock.advance(5_000)
  button.dispatch('click', { detail: 1 })
  assert.deepEqual(it.sent(), [])
})

test('a press held while the approval changes answers neither, by pointer or by key', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  const button = it.button('Allow once')
  button.dispatch('pointerdown')
  await it.ready([b])
  button.dispatch('click', { detail: 1 })
  button.dispatch('keydown', { key: 'Enter' })
  await it.ready([a])
  button.dispatch('click', { detail: 0 })
  assert.deepEqual(it.sent(), [])
})

test('the second click of a double-click never answers, however long the buttons have been there', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  for (const label of ALL) it.click(label, 2)
  assert.deepEqual(it.sent(), [])
  it.click('Allow once', 1)
  assert.equal(it.sent().length, 1)
})

/** Nothing is sent by a press now, and one is a second later. */
async function newAgain(it: ReturnType<typeof approvalRig>, label = 'Deny') {
  const before = it.sent().length
  it.click(label)
  assert.equal(it.sent().length, before, 'new again')
  await it.later()
  it.click(label)
  assert.equal(it.sent().length, before + 1)
}

const long = approval({ id: 'a', askedAt: 100, target: { kind: 'command', text: 'x'.repeat(201) } })

test('the buttons are new again after Show all, which may have moved them and turned them on', async () => {
  const it = approvalRig(fake.document)
  await it.ready([long])
  it.click('Show all')
  await newAgain(it, 'Allow once')
})

test('and as a second one waits, and as it stops waiting', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  it.see([a, b])
  await newAgain(it)
})

test('and as the line above goes', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a, b])
  await it.ready([b])
  assert.equal(it.text('pk-approval-ended'), 'That question has ended.')
  await it.clock.advance(3_000)
  assert.equal(it.text('pk-approval-ended'), null)
  await newAgain(it)
})

test('and as contact comes back', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  it.see([a], { lost: true })
  await it.later()
  it.see([a])
  await newAgain(it)
})

test('and as the card comes out from behind a question', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  it.card.setBehind(true)
  assert.equal((it.root as unknown as { inert: boolean }).inert, true)
  await it.later()
  it.card.setBehind(false)
  assert.equal((it.root as unknown as { inert: boolean }).inert, false)
  await newAgain(it)
})

test('and once the page has moved them, or a resize has', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  const at = (top: number) => {
    for (const button of it.root.all((node) => node.tagName === 'button')) {
      button.getBoundingClientRect = () => ({ left: 0, top, width: 80, height: 24 })
    }
  }
  at(100)
  it.mutate()
  await newAgain(it)
  await it.answer(done(null))
  await it.ready([b])
  at(140)
  ;(fake.document.defaultView as unknown as { fire(type: string): void }).fire('resize')
  await newAgain(it)
})

test('and once what lay over one has gone', async () => {
  const it = approvalRig(fake.document)
  const document = fake.document as unknown as { elementFromPoint?: () => unknown }
  await it.ready([a])
  let over: FakeElement | null = fake.document.createElement('div')
  document.elementFromPoint = () => over ?? it.button('Deny')
  it.mutate()
  await it.later()
  over = null
  it.mutate()
  await newAgain(it)
})

test('a change that moves and covers nothing leaves them as they are', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  it.mutate()
  it.see([a])
  it.click('Deny')
  assert.equal(it.sent().length, 1)
})

/** What a pointer's press does outside the card, as the page's window sees it first. */
function outside(at: { x: number; y: number }, type = 'pointerdown') {
  let stopped = false
  const other = fake.document.createElement('canvas')
  fake.document.defaultView.fire(type, {
    target: other,
    clientX: at.x,
    clientY: at.y,
    preventDefault() {},
    stopPropagation: () => void (stopped = true)
  })
  return stopped
}

test('the second click of a double-click reaches nothing that stood behind the card', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  const button = it.button('Allow once')
  button.dispatch('pointerdown')
  button.dispatch('click', { detail: 1, clientX: 50, clientY: 60 })
  await it.answer(done(null))
  for (const type of ['pointerdown', 'mousedown', 'click']) assert.equal(outside({ x: 52, y: 61 }, type), true, type)
  assert.equal(outside({ x: 90, y: 60 }), false, 'elsewhere')
  await it.later()
  assert.equal(outside({ x: 50, y: 60 }), false, 'a second later')
})

test('a button that scrolling has moved is new', async () => {
  const it = approvalRig(fake.document)
  await it.ready([a])
  it.button('Allow once').getBoundingClientRect = () => ({ left: 10, top: 300, width: 80, height: 28 })
  fake.document.defaultView.fire('scroll')
  it.click('Allow once')
  assert.deepEqual(it.sent(), [])
  await it.later()
  it.click('Allow once')
  assert.equal(it.sent().length, 1)
})
