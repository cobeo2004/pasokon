// Trying again from the No room list, and when the list closes.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Result } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { buttons, off, press, read, seen, withClass } from '../../testing/fake-surface.ts'
import { app, bot, full, roomPage, short, web } from '../../testing/room-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const setUp = (spaces?: Parameters<typeof roomPage>[1]) => roomPage(fake.document, spaces)

test('Start waits for a place, then starts the first computer and closes the list', async () => {
  const r = setUp()
  r.outside.focus()
  r.refuseStart()
  assert.equal(off(r.button('Start app')), true)
  press(r.button('Start app'))
  assert.deepEqual(r.calls, [])
  r.next([app, web, { ...bot, status: { kind: 'suspended', why: 'person' } }], 1)
  assert.equal(off(r.button('Start app')), false)
  press(r.button('Start app'))
  press(r.button('Start app'))
  assert.deepEqual(r.calls, [['space.run', { spaceId: 'app', op: 'start' }]])
  await r.answer(done(null))
  assert.equal(seen(r.element), false)
  assert.ok(fake.document.activeElement !== r.outside)
  assert.equal(r.elsewhere(), 1, 'it closed by itself, so the page puts the focus on a heading')
})

test('a newer refusal takes the place of the older one, whose answer then says nothing', async () => {
  const r = setUp()
  r.refuseStart(short)
  press(r.button('Start app'))
  r.next([app, { ...web, status: { kind: 'suspended', why: 'person' } }, bot])
  r.made.offer({ kind: 'run', spaceId: 'web', op: 'resume' }, full)
  assert.equal(r.text(), '2 computers are already running.')
  await r.answer(fail('backend_failed', 'An old refusal.'))
  assert.deepEqual([seen(r.element), read(r.element, 'pk-refused')], [true, []])
})

test('a repeat that is refused for room again shows the new reason; other refusals go under it', async () => {
  const r = setUp()
  r.refuseStart(short)
  press(r.button('Start app'))
  await r.answer(fail('not_enough_memory', 'Still 1 GB short.'))
  assert.equal(r.text(), 'Still 1 GB short.')
  press(r.button('Start app'))
  await r.answer(fail('backend_failed', 'Docker broke.'))
  assert.deepEqual(read(r.element, 'pk-refused'), ['Docker broke.'])
})

test('Start one is asked for again through what asked, and closes once it works', async () => {
  const r = setUp([web, bot])
  const answers: ((result: Result<unknown>) => void)[] = []
  const again = () => new Promise<Result<unknown>>((resolve) => answers.push(resolve))
  r.made.offer({ kind: 'start-one', workspace: { id: 'ws-app', name: 'app' }, again }, short)
  press(r.button('Start app'))
  press(r.button('Start app'))
  assert.equal(answers.length, 1)
  answers[0]!(done(null))
  await r.clock.advance(0)
  assert.equal(seen(r.element), false)
})

test('a failed Start one from the list says why under the button, and is heard', async () => {
  const r = setUp([web, bot])
  const again = async () => fail('backend_failed', 'Docker broke.')
  r.made.offer({ kind: 'start-one', workspace: { id: 'ws-app', name: 'app' }, again }, short)
  press(r.button('Start app'))
  await r.clock.advance(0)
  assert.deepEqual(read(r.element, 'pk-refused'), ['Docker broke.'])
  assert.deepEqual(r.said.at(-1), 'Docker broke.')
})

test('a repeat refused after Close is only heard', async () => {
  const r = setUp()
  r.refuseStart(short)
  press(r.button('Start app'))
  press(r.button('Close'))
  await r.answer(fail('not_enough_memory', 'Late.'))
  assert.deepEqual([seen(r.element), r.said.at(-1)], [false, 'Late.'])
})

test('the request follows the button, and what was refused is remembered', async () => {
  const paused = { ...web, status: { kind: 'suspended', why: 'person' } as const }
  const r = setUp([app, paused, bot])
  r.made.offer({ kind: 'run', spaceId: 'web', op: 'resume' }, short)
  r.next([app, { ...web, status: { kind: 'stopped' } }, bot])
  press(r.button('Start web'))
  assert.deepEqual(r.calls, [['space.run', { spaceId: 'web', op: 'start' }]])
  await r.answer(fail('not_enough_memory', 'Still short.'))
  r.next([app, paused, bot])
  press(r.button('Resume web'))
  assert.deepEqual(r.calls.at(-1), ['space.run', { spaceId: 'web', op: 'resume' }])
})

test('the Reset question is withdrawn as the computer becomes busy, and its yes then sends nothing', () => {
  const r = setUp()
  r.made.offer({ kind: 'run', spaceId: 'web', op: 'reset' }, short)
  press(r.button('Reset web…'))
  const { yes } = r.question()!
  r.next([app, { ...web, status: { kind: 'busy', op: 'stopping' } }, bot])
  assert.equal(r.question(), null)
  press(yes)
  assert.deepEqual(r.calls, [])
  assert.equal(off(r.button('Reset web…')), true)
})

const refuseRunning = (r: ReturnType<typeof setUp>, op: 'restart' | 'reset') =>
  r.made.offer({ kind: 'run', spaceId: 'web', op }, short)

test('a restart refused to a running computer stays listed until it has gone down and come back', () => {
  const r = setUp()
  refuseRunning(r, 'restart')
  r.next([app, web, bot])
  assert.equal(seen(r.element), true)
  r.next([app, { ...web, status: { kind: 'busy', op: 'restarting' } }, bot])
  assert.equal(seen(r.element), true)
  r.next([app, web, bot])
  assert.equal(seen(r.element), false)
})

test('Restart is tried again at once', async () => {
  const r = setUp()
  refuseRunning(r, 'restart')
  press(r.button('Restart web'))
  assert.deepEqual(r.calls, [['space.run', { spaceId: 'web', op: 'restart' }]])
  await r.answer(done(null))
  assert.equal(seen(r.element), false)
})

test('Reset asks its question again before it is tried again', async () => {
  const r = setUp()
  refuseRunning(r, 'reset')
  press(r.button('Reset web…'))
  assert.equal(r.question()!.text, 'Reset web? Everything on it is erased and it starts fresh.')
  assert.equal(fake.document.activeElement, r.question()!.no)
  press(r.question()!.no)
  assert.equal(fake.document.activeElement, r.button('Reset web…'))
  assert.deepEqual(r.calls, [])
  press(r.button('Reset web…'))
  press(r.question()!.yes)
  assert.deepEqual(r.calls, [['space.run', { spaceId: 'web', op: 'reset' }]])
  await r.answer(done(null))
  assert.equal(seen(r.element), false)
})

test('the Reset question goes without contact, when its place is taken and with a newer refusal', () => {
  const r = setUp()
  r.made.offer({ kind: 'run', spaceId: 'app', op: 'reset' }, full)
  r.next([app, web, bot], 1)
  press(r.button('Reset app…'))
  r.next([app, web, bot], 2)
  assert.equal(r.question(), null, 'the place was taken')
  r.next([app, web, bot], 1)
  press(r.button('Reset app…'))
  r.store.lost = true
  r.made.update()
  assert.equal(r.question(), null, 'contact was lost')
  r.store.lost = false
  r.made.update()
  press(r.button('Reset app…'))
  r.refuseStart(short)
  assert.equal(r.question(), null, 'another refusal took over')
  assert.deepEqual(r.calls, [])
})

test('one question is open at a time: a row’s takes the place of Reset’s, and back', () => {
  const r = setUp()
  refuseRunning(r, 'reset')
  press(r.button('Reset web…'))
  press(buttons(r.element, 'Stop…')[0]!)
  assert.equal(r.question()!.text, 'Stop bot? Its files are kept, but open apps close and unsaved work is lost.')
  press(r.button('Reset web…'))
  assert.match(r.question()!.text, /^Reset web\?/)
  assert.equal(withClass(r.element, 'pk-confirm').length, 1)
  assert.deepEqual(r.calls, [])
})

test('the form has no repeat, and its list closes when the form makes one', () => {
  const r = setUp()
  r.made.offer({ kind: 'form' }, full)
  assert.equal(r.element.textContent!.includes('Then press Create again.'), true)
  assert.equal(buttons(r.element, 'Start app').length, 0)
  r.made.made('start-one', 'ws-app')
  assert.equal(seen(r.element), true)
  r.made.made('form')
  assert.equal(seen(r.element), false)
})

test('Close closes; with nowhere to go back to, the focus is handed on', () => {
  const r = setUp()
  r.outside.focus()
  r.refuseStart()
  r.outside.hidden = true
  press(r.button('Close'))
  assert.equal(seen(r.element), false)
  assert.equal(r.elsewhere(), 1)
})

test('it closes by itself when the refused computer runs or is gone', () => {
  for (const after of [[{ ...app, status: { kind: 'running' } as const }, web], [web]]) {
    const r = setUp()
    r.refuseStart()
    r.next(after)
    assert.equal(seen(r.element), false)
    r.next([app, web])
    assert.equal(seen(r.element), false, 'and stays closed')
  }
})

test('without contact every button is off and does nothing', () => {
  const r = setUp()
  r.refuseStart(short)
  r.store.lost = true
  r.made.update()
  for (const button of r.element.all((node) => node.tagName === 'button' && seen(node))) {
    assert.equal(off(button), true, button.textContent!)
    press(button)
  }
  assert.deepEqual([r.calls.length, seen(r.element)], [0, true])
})

test('a Stop question whose button turns into Suspend leaves the focus on the heading, not on Suspend', () => {
  const stuck = { ...web, can: { ...web.can, suspend: false } }
  const r = setUp([app, stuck, bot])
  r.made.offer({ kind: 'run', spaceId: 'app', op: 'start' }, full)
  press(buttons(r.element, 'Stop…')[0]!)
  r.next([app, web, bot])
  assert.equal(r.question(), null)
  assert.ok(fake.document.activeElement === r.heading())
  assert.equal(buttons(r.element, 'Stop…').length, 0)
})

test('the Reset question, withdrawn, leaves the focus on the heading', () => {
  const r = setUp()
  r.made.offer({ kind: 'run', spaceId: 'web', op: 'reset' }, short)
  press(r.button('Reset web…'))
  r.next([app, { ...web, status: { kind: 'busy', op: 'stopping' } }, bot])
  assert.ok(fake.document.activeElement === r.heading())
})
