import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Failure, Snapshot, Space } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, off, press, read, seen, withClass } from '../../testing/fake-surface.ts'
import { snapshot, space } from '../../testing/snapshots.ts'
import { createNoRoom } from './no-room.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const app = space('app', { status: { kind: 'stopped' } })
const web = space('web')
const bot = space('bot')
const full: Failure = { code: 'space_limit_reached', message: 'Too many.' }
const short: Failure = { code: 'not_enough_memory', message: 'This needs 2 GB more.' }
const at = (spaces: Space[], count = 2) => snapshot(1, { spaces, running: { count, max: 2 } })

function setUp(spaces = [app, web, bot]) {
  const host = fakeSurface(fake.document, at(spaces))
  const said: string[] = []
  let elsewhere = 0
  const made = createNoRoom(host.surface, { say: (text) => void said.push(text), onClosed: () => void elsewhere++ })
  const element = made.element as unknown as FakeElement
  const outside = fake.document.createElement('button')
  fake.document.body.append(outside, element)
  made.update()
  return {
    ...host,
    made,
    element,
    outside,
    said,
    elsewhere: () => elsewhere,
    button: (label: string) => buttons(element, label)[0]!,
    heading: () => withClass(element, 'pk-part-heading')[0]!,
    text: () => (seen(element) ? read(element, 'pk-part-heading')[0]! : null),
    names: () => read(element, 'pk-room-name'),
    next(next: Space[], count?: number) {
      host.store.snapshot = at(next, count)
      made.update()
    },
    refuseStart(error: Failure = full, options?: { focus: boolean }) {
      return made.offer({ kind: 'run', spaceId: 'app', op: 'start' }, error, options)
    },
    /** The question on show, and its Cancel and yes. */
    question() {
      const [box] = withClass(element, 'pk-confirm')
      if (!box) return null
      const [no, yes] = box.children[1]!.children
      return { text: box.children[0]!.textContent, no: no!, yes: yes! }
    }
  }
}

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
  assert.equal(fake.document.activeElement, r.outside, 'the focus is back where it was')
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
  const answers: ((ok: boolean) => void)[] = []
  const again = () => new Promise<boolean>((resolve) => answers.push(resolve))
  r.made.offer({ kind: 'start-one', workspace: { id: 'ws-app', name: 'app' }, again }, short)
  press(r.button('Start app'))
  press(r.button('Start app'))
  assert.equal(answers.length, 1)
  answers[0]!(true)
  await r.clock.advance(0)
  assert.equal(seen(r.element), false)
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
  r.made.made('start-one')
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
