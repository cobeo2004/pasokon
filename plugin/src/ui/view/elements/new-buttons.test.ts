import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { fakeClock } from '../../testing/fake-clock.ts'
import { el } from './el.ts'
import { guardNewButtons, whereIs } from './new-buttons.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/** A guarded part with one button, which holds a name of its own, and the presses that got through. */
function rig(stamp?: (button: Element) => string) {
  const clock = fakeClock()
  const name = el('bdi', null, 'Build box')
  const button = el('button', { type: 'button' }, 'Show ', name)
  const part = el('div', null, button)
  fake.document.body.append(part as never)
  let presses = 0
  button.addEventListener('click', () => presses++)
  const look = guardNewButtons(part, clock.setTimer, 1_000, stamp)
  return {
    clock,
    look,
    button: button as unknown as FakeElement,
    name: name as unknown as FakeElement,
    presses: () => presses
  }
}

test('a press on what a button holds is a press on the button', async () => {
  const it = rig()
  it.look(null)
  it.name.dispatch('pointerdown')
  it.name.dispatch('click', { detail: 1 })
  assert.equal(it.presses(), 0)
  await it.clock.advance(1_000)
  it.name.dispatch('pointerdown')
  it.name.dispatch('click', { detail: 1 })
  assert.equal(it.presses(), 1)
})

test('a button whose stamp changed is new again, and one whose stamp stayed is not', async () => {
  let place = 'here'
  const it = rig(() => place)
  it.look(null)
  await it.clock.advance(1_000)
  it.look(null)
  it.button.dispatch('click', { detail: 0 })
  assert.equal(it.presses(), 1)

  place = 'there'
  it.look(null)
  it.button.dispatch('click', { detail: 0 })
  assert.equal(it.presses(), 1)
  await it.clock.advance(999)
  it.button.dispatch('click', { detail: 0 })
  assert.equal(it.presses(), 1)
  await it.clock.advance(1)
  it.button.dispatch('click', { detail: 0 })
  assert.equal(it.presses(), 2)
})

test('where a button is says its place, its size and whether something lies over it', () => {
  const it = rig()
  const button = it.button as unknown as HTMLElement
  it.button.getBoundingClientRect = () => ({ left: 10.4, top: 20, width: 80, height: 24 })
  const document = fake.document as unknown as { elementFromPoint?: (x: number, y: number) => unknown }
  const plain = whereIs(button)
  assert.equal(plain, '10 20 80 24 false', 'a document that cannot say what is on top')

  const points: [number, number][] = []
  document.elementFromPoint = (x, y) => (points.push([x, y]), it.name)
  assert.equal(whereIs(button), plain, 'what it holds is not over it')
  assert.ok(points.length >= 5 && points.every(([x, y]) => x > 10 && x < 91 && y > 20 && y < 44), 'asked inside it')

  const other = el('div') as unknown as FakeElement
  document.elementFromPoint = (x) => (x > 70 ? other : it.button)
  assert.equal(whereIs(button), '10 20 80 24 true', 'part of it covered')
  document.elementFromPoint = () => null
  assert.equal(whereIs(button), '10 20 80 24 true', 'out of the window')
})
