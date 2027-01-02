// The No room list: opening it, and making room from its rows.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { fail } from '../../core/result.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { buttons, off, press, read, seen } from '../../testing/fake-surface.ts'
import { remoteSpace } from '../../testing/snapshots.ts'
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

test('Stop asks first by what the button does, not by what it reads', () => {
  const r = setUp()
  r.refuseStart(short)
  const stop = buttons(r.element, 'Stop…')[1]!
  stop.textContent = 'End…'
  press(stop)
  assert.equal(r.question()!.text, 'Stop web? Its files are kept, but open apps close and unsaved work is lost.')
  assert.deepEqual(r.calls, [])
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

for (const tag of ['canvas', 'textarea', 'input']) {
  test(`a refusal that arrives with the focus in a ${tag} takes none, and is announced`, () => {
    const r = setUp()
    const typing = fake.document.createElement(tag)
    fake.document.body.append(typing)
    typing.focus()
    assert.equal(r.refuseStart(), true)
    assert.equal(fake.document.activeElement, typing)
    assert.equal(seen(r.element), true)
    assert.deepEqual(r.said, ['2 computers are already running.'])
  })
}

test('the form’s own refusal takes the focus from a field of the form, not from any other field', () => {
  for (const inside of [true, false]) {
    const r = setUp()
    const form = fake.document.createElement('form')
    const field = fake.document.createElement('input')
    if (inside) form.append(field)
    fake.document.body.append(form, ...(inside ? [] : [field]))
    field.focus()
    r.made.offer({ kind: 'form' }, short, { form: form as unknown as Element })
    assert.equal(fake.document.activeElement, inside ? r.heading() : field)
  }
})

test('a withdrawn Stop question leaves the focus on the list’s heading', () => {
  const r = setUp()
  r.refuseStart(short)
  press(buttons(r.element, 'Stop…')[0]!)
  r.store.lost = true
  r.made.update()
  assert.ok(fake.document.activeElement === r.heading())
})

test('a Suspend refused after the list was closed is heard, and is not in the next list', async () => {
  for (const reopenedFirst of [false, true]) {
    const r = setUp()
    r.refuseStart()
    press(buttons(r.element, 'Suspend')[0]!)
    press(r.button('Close'))
    if (reopenedFirst) r.refuseStart()
    await r.answer(fail('space_busy', 'It is busy.'))
    if (!reopenedFirst) r.refuseStart()
    assert.deepEqual(read(r.element, 'pk-refused'), [])
    assert.ok(r.said.includes('It is busy.'))
  }
})

test('a Suspend refused after a newer refusal took the open list still shows on its row', async () => {
  const r = setUp()
  r.refuseStart()
  press(buttons(r.element, 'Suspend')[0]!)
  r.refuseStart(short)
  await r.answer(fail('space_busy', 'It is busy.'))
  assert.deepEqual(read(r.element, 'pk-refused'), ['It is busy.'])
})

// Keys sent to the picture go to the computer, and whoever was last on a button did not mean that.
test('a list opened from the picture does not give the focus back to it, however it closes', () => {
  for (const close of ['snapshot', 'press']) {
    const r = setUp()
    const canvas = fake.document.createElement('canvas')
    fake.document.body.append(canvas)
    canvas.focus()
    r.refuseStart()
    buttons(r.element, 'Suspend')[0]!.focus()
    if (close === 'snapshot') r.next([{ ...app, status: { kind: 'running' } }, web, bot])
    else press(r.button('Close'))
    assert.equal(seen(r.element), false, close)
    assert.notEqual(fake.document.activeElement, canvas, close)
    assert.equal(r.elsewhere(), 1, close)
  }
})

test('a Stop… that turns into Suspend under the focus gives the focus to the list’s heading', () => {
  const cannot = { ...bot, can: { ...bot.can, suspend: false } }
  const r = setUp([app, web, cannot])
  r.refuseStart()
  const [stop] = buttons(r.element, 'Stop…')
  stop!.focus()
  r.next([app, web, cannot])
  assert.ok(fake.document.activeElement === stop, 'nothing turned')
  r.next([app, web, bot])
  assert.equal(stop!.textContent, 'Suspend')
  assert.ok(fake.document.activeElement === r.heading())
})

test('Connect again for a remote computer that failed sends a start', () => {
  const far = remoteSpace('app', { status: { kind: 'failed', message: 'x' } })
  const r = setUp([far, web, bot])
  r.made.offer({ kind: 'run', spaceId: 'app', op: 'restart' }, short)
  press(r.button('Connect again'))
  assert.deepEqual(r.calls, [['space.run', { spaceId: 'app', op: 'start' }]])
})
