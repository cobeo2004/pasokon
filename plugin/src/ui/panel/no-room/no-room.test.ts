// The No room list: opening it, and making room from its rows.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { fail } from '../../core/result.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { buttons, off, press, read, seen } from '../../testing/fake-surface.ts'
import { app, bot, roomPage, short, web } from '../../testing/room-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const setUp = (spaces?: Parameters<typeof roomPage>[1]) => roomPage(fake.document, spaces)

test('a refusal for room opens the list with the focus on its heading; others open nothing', () => {
  const r = setUp()
  assert.equal(r.refuseStart({ code: 'backend_failed', message: 'x' }), false)
  assert.equal(seen(r.element), false)
  assert.equal(r.refuseStart(), true)
  assert.equal(r.text(), '2 computers are already running.')
  assert.equal(fake.document.activeElement, r.heading())
  assert.deepEqual(r.names(), ['bot', 'web'])
})

test('it can open without taking the focus, and is then announced', () => {
  const r = setUp()
  r.outside.focus()
  r.refuseStart(short, { focus: false })
  assert.equal(fake.document.activeElement, r.outside)
  assert.deepEqual(r.said, ['This needs 2 GB more.'])
})

test('Suspend sends once, is off until answered, and a refusal shows under its row', async () => {
  const r = setUp()
  r.refuseStart()
  const [suspend] = buttons(r.element, 'Suspend')
  press(suspend!)
  press(suspend!)
  assert.deepEqual(r.calls, [['space.run', { spaceId: 'bot', op: 'suspend' }]])
  assert.equal(off(suspend!), true)
  await r.answer(fail('space_busy', 'It is busy.'))
  assert.deepEqual(read(r.element, 'pk-refused'), ['It is busy.'])
  assert.equal(off(suspend!), false)
})

test('Stop… asks first: Cancel sends nothing, yes sends stop', () => {
  const r = setUp()
  r.refuseStart(short)
  press(buttons(r.element, 'Stop…')[1]!)
  assert.equal(r.question()!.text, 'Stop web? Its files are kept, but open apps close and unsaved work is lost.')
  assert.equal(fake.document.activeElement, r.question()!.no)
  press(r.question()!.no)
  assert.deepEqual(r.calls, [])
  press(buttons(r.element, 'Stop…')[1]!)
  press(r.question()!.yes)
  assert.deepEqual(r.calls, [['space.run', { spaceId: 'web', op: 'stop' }]])
})

test('the question goes with its computer, and without contact', () => {
  const r = setUp()
  r.refuseStart(short)
  press(buttons(r.element, 'Stop…')[1]!)
  r.next([app, bot])
  assert.equal(r.question(), null)
  press(buttons(r.element, 'Stop…')[0]!)
  r.store.lost = true
  r.made.update()
  assert.equal(r.question(), null)
  assert.deepEqual(r.calls, [])
})
