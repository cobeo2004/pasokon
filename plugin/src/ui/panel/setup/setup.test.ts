import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { HealthCheck, Snapshot } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, off, press, read, seen, withClass } from '../../testing/fake-surface.ts'
import { snapshot } from '../../testing/snapshots.ts'
import { createSetup } from './setup.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const docker: HealthCheck = {
  id: 'docker',
  title: 'Docker is running',
  status: 'failed',
  detail: 'Docker is not running.',
  fix: { kind: 'command', command: 'open -a Docker' },
  progress: null
}
const image: HealthCheck = {
  id: 'image',
  title: 'Desktop image',
  status: 'failed',
  detail: 'It is not downloaded.',
  fix: { kind: 'action', label: 'Download' },
  progress: null
}
const blocked = (rev: number, checks = [docker, image], state: Snapshot['health']['state'] = 'blocked') =>
  snapshot(rev, { health: { state, checks } })

function setUp(first = blocked(1)) {
  const host = fakeSurface(fake.document, first)
  const said: string[] = []
  let gone = 0
  const setup = createSetup(host.surface, { say: (text) => void said.push(text), onGone: () => void gone++ })
  const element = setup.element as unknown as FakeElement
  fake.document.body.append(element)
  setup.update()
  return {
    ...host,
    said,
    element,
    gone: () => gone,
    button: (label: string) => buttons(element, label)[0]!,
    next(rev: number, checks?: HealthCheck[], state?: Snapshot['health']['state']) {
      host.store.snapshot = blocked(rev, checks, state)
      setup.update()
    },
    lose() {
      host.store.lost = true
      setup.update()
    }
  }
}

test('it is hidden while health is ok, and shows each check when it is not', () => {
  const ok = setUp(snapshot(1))
  assert.equal(seen(ok.element), false)
  const setup = setUp()
  assert.equal(seen(setup.element), true)
  assert.deepEqual(read(setup.element, 'pk-check-title'), ['Docker is running', 'Desktop image'])
  assert.deepEqual(read(setup.element, 'pk-check-word'), ['Needs fixing', 'Needs fixing'])
  assert.deepEqual(read(setup.element, 'pk-command'), ['open -a Docker'])
})

test('Copy sends the check, and reads Copied for 4 s, which is said', async () => {
  const setup = setUp()
  press(setup.button('Copy'))
  assert.deepEqual(setup.calls, [['setup.copyCommand', { check: 'docker' }]])
  assert.deepEqual(setup.said, [])
  await setup.answer(done(null))
  assert.deepEqual([buttons(setup.element, 'Copied').length, setup.said], [1, ['Copied']])
  await setup.clock.advance(3999)
  assert.equal(buttons(setup.element, 'Copied').length, 1)
  await setup.clock.advance(1)
  assert.equal(buttons(setup.element, 'Copy').length, 1)
})

test('an action sends the check once, stays off until answered, and a refusal stays until the next press', async () => {
  const setup = setUp()
  press(setup.button('Download'))
  press(setup.button('Download'))
  assert.deepEqual(setup.calls, [['setup.run', { check: 'image' }]])
  assert.equal(off(setup.button('Download')), true)
  await setup.answer(fail('backend_failed', 'No space left.'))
  assert.deepEqual(read(setup.element, 'pk-refused'), ['No space left.'])
  assert.deepEqual(setup.said, ['No space left.'])
  setup.next(2)
  assert.deepEqual(read(setup.element, 'pk-refused'), ['No space left.'])
  press(setup.button('Download'))
  assert.deepEqual(read(setup.element, 'pk-refused'), [])
  await setup.answer(done(null))
  assert.equal(off(setup.button('Download')), false)
})

test('a request that never arrives is a refusal like any other', async () => {
  const setup = setUp()
  press(setup.button('Download'))
  await setup.answer(Promise.reject(new Error('gone')))
  assert.deepEqual(read(setup.element, 'pk-refused'), ['Something went wrong with this computer.'])
})

test('Snapshots during a download keep each row and the focus, and draw the bar', () => {
  const setup = setUp()
  const download = setup.button('Download')
  download.focus()
  const rows = withClass(setup.element, 'pk-check')
  setup.next(2, [docker, { ...image, status: 'checking', progress: 0.42 }])
  assert.deepEqual(withClass(setup.element, 'pk-check'), rows)
  assert.equal(fake.document.activeElement, download)
  assert.equal(off(download), true)
  const [bar] = setup.element.all((node) => node.tagName === 'progress' && seen(node))
  assert.equal(bar!.getAttribute('value'), '0.42')
  assert.deepEqual(read(setup.element, 'pk-percent'), ['42%'])
  setup.next(3, [docker, { ...image, status: 'checking' }])
  assert.equal(bar!.getAttribute('value'), null)
  assert.deepEqual(read(setup.element, 'pk-percent'), [])
})

test('a row that changes place keeps the focus', () => {
  const setup = setUp()
  const download = setup.button('Download')
  download.focus()
  fake.document.activeElement = download
  setup.next(2, [image, docker])
  assert.deepEqual(read(setup.element, 'pk-check-title'), ['Desktop image', 'Docker is running'])
  assert.equal(fake.document.activeElement, download)
})

test('a button that goes while it has the focus leaves it on the heading', () => {
  const setup = setUp()
  setup.button('Download').focus()
  setup.next(2, [docker, { ...image, status: 'ok' }])
  assert.equal(fake.document.activeElement, withClass(setup.element, 'pk-part-heading')[0])
})

test('a press that began on one command runs nothing once the command has changed', () => {
  const setup = setUp()
  const copy = setup.button('Copy')
  copy.dispatch('pointerdown')
  setup.next(2, [{ ...docker, fix: { kind: 'command', command: 'brew install docker' } }, image])
  copy.dispatch('click', { detail: 1 })
  assert.deepEqual(setup.calls, [])
})

test('Check again asks once and is off until answered, or while health is checking', async () => {
  const setup = setUp()
  press(setup.button('Check again'))
  press(setup.button('Check again'))
  assert.deepEqual(setup.calls, [['setup.recheck', undefined]])
  assert.equal(off(setup.button('Check again')), true)
  await setup.answer(fail('backend_failed', 'No answer.'))
  assert.deepEqual(read(setup.element, 'pk-refused'), ['No answer.'])
  setup.next(2, undefined, 'checking')
  assert.equal(off(setup.button('Check again')), true)
  setup.next(3)
  press(setup.button('Check again'))
  assert.deepEqual(read(setup.element, 'pk-refused'), [])
})

test('without contact every button is off and sends nothing', () => {
  const setup = setUp()
  setup.lose()
  for (const label of ['Copy', 'Download', 'Check again']) {
    assert.equal(off(setup.button(label)), true, label)
    press(setup.button(label))
  }
  assert.deepEqual(setup.calls, [])
})

test('once health is ok nothing is kept for next time', async () => {
  const setup = setUp()
  press(setup.button('Download'))
  await setup.answer(fail('backend_failed', 'No space left.'))
  setup.next(2, [], 'ok')
  assert.equal(seen(setup.element), false)
  setup.next(3)
  assert.deepEqual(read(setup.element, 'pk-refused'), [])
})

test('a second copy takes “Copied” away until it is answered', async () => {
  const setup = setUp()
  press(setup.button('Copy'))
  await setup.answer(done(null))
  press(setup.button('Copied'))
  assert.equal(buttons(setup.element, 'Copied').length, 0)
  await setup.answer(fail('backend_failed', 'No clipboard.'))
  assert.equal(buttons(setup.element, 'Copied').length, 0)
  assert.deepEqual(read(setup.element, 'pk-refused'), ['No clipboard.'])
})

test('it tells who listens when it goes while it has the focus, and not otherwise', () => {
  const focused = setUp()
  focused.button('Check again').focus()
  focused.next(2, [], 'ok')
  focused.next(3, [], 'ok')
  assert.equal(focused.gone(), 1)
  const elsewhere = setUp()
  const other = fake.document.createElement('button')
  fake.document.body.append(other)
  other.focus()
  elsewhere.next(2, [], 'ok')
  assert.equal(elsewhere.gone(), 0)
})
