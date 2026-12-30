import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { HealthCheck, Snapshot } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, off, press, read, seen } from '../../testing/fake-surface.ts'
import { snapshot } from '../../testing/snapshots.ts'
import { createFixes } from './fixes.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const ok: HealthCheck = { id: 'docker', title: 'Docker', status: 'ok', detail: '', fix: null, progress: null }
const path: HealthCheck = {
  id: 'path',
  title: 'pasokon on PATH',
  status: 'failed',
  detail: 'Not found.',
  fix: { kind: 'command', command: 'ln -s a b' },
  progress: null
}
const image: HealthCheck = { ...path, id: 'image', title: 'Desktop image', fix: { kind: 'action', label: 'Download' } }
const at = (checks: HealthCheck[], state: Snapshot['health']['state'] = 'ok') => snapshot(1, { health: { state, checks } })

function setUp(checks = [ok, path, image]) {
  const host = fakeSurface(fake.document, at(checks))
  const said: string[] = []
  let gone = 0
  const fixes = createFixes(host.surface, { say: (text) => void said.push(text), onGone: () => void gone++ })
  const element = fixes.element as unknown as FakeElement
  const outside = fake.document.createElement('button')
  fake.document.body.append(outside, element)
  fixes.update()
  const toggle = () => element.children[0]!
  return {
    ...host,
    element,
    outside,
    said,
    toggle,
    gone: () => gone,
    open: () => press(toggle()),
    button: (label: string) => buttons(element, label)[0]!,
    titles: () => read(element, 'pk-check-title'),
    next(next: HealthCheck[], state?: Snapshot['health']['state']) {
      host.store.snapshot = at(next, state)
      fixes.update()
    },
    lose() {
      host.store.lost = true
      fixes.update()
    }
  }
}

test('with nothing failed there is nothing: optional and checking do not count', () => {
  const r = setUp([ok, { ...path, status: 'optional_missing' }, { ...image, status: 'checking' }])
  assert.equal(seen(r.element), false)
  assert.deepEqual(r.said, [])
})

test('one row, closed at first, which takes no focus', () => {
  const r = setUp([ok])
  r.outside.focus()
  r.next([ok, path, image])
  assert.equal(seen(r.element), true)
  assert.equal(r.toggle().textContent, '2 things need fixing')
  assert.equal(r.toggle().getAttribute('aria-expanded'), 'false')
  assert.deepEqual(r.titles(), [])
  assert.equal(fake.document.activeElement, r.outside)
})

test('open, it lists the failed checks with their fixes and Check again, and closes again', () => {
  const r = setUp()
  r.open()
  assert.equal(r.toggle().getAttribute('aria-expanded'), 'true')
  assert.deepEqual(r.titles(), ['pasokon on PATH', 'Desktop image'])
  press(r.button('Copy'))
  press(r.button('Download'))
  press(r.button('Check again'))
  assert.deepEqual(r.calls, [
    ['setup.copyCommand', { check: 'path' }],
    ['setup.run', { check: 'image' }],
    ['setup.recheck', undefined]
  ])
  r.open()
  assert.deepEqual([r.toggle().getAttribute('aria-expanded'), r.titles()], ['false', []])
})

test('closed again, a late answer or the Copied timer does not open it', async () => {
  const r = setUp()
  r.open()
  press(r.button('Copy'))
  await r.answer(done(null))
  press(r.button('Check again'))
  r.open()
  await r.answer(done(null))
  await r.clock.advance(4000)
  assert.equal(r.toggle().getAttribute('aria-expanded'), 'false')
  assert.deepEqual(r.titles(), [])
})

test('a Snapshot neither opens nor closes it', () => {
  const r = setUp()
  r.next([ok, path])
  assert.deepEqual(r.titles(), [])
  r.open()
  r.next([ok, path, image])
  r.next([ok, image])
  assert.deepEqual([r.toggle().getAttribute('aria-expanded'), r.titles()], ['true', ['Desktop image']])
})

test('the text is said once each time the number goes up', () => {
  const r = setUp([ok, path])
  r.next([ok, path])
  r.next([ok, path, image])
  r.next([ok, image])
  r.next([ok, image], 'blocked')
  r.next([ok, image])
  r.next([ok])
  r.next([ok, image])
  assert.deepEqual(r.said, ['1 thing needs fixing', '2 things need fixing', '1 thing needs fixing'])
})

test('a check being fixed stays listed until it is ok', () => {
  const r = setUp([ok, image])
  r.open()
  r.next([ok, { ...image, status: 'checking', progress: 0.3 }])
  assert.deepEqual([seen(r.element), r.titles()], [true, ['Desktop image']])
  r.next([ok, { ...image, status: 'ok', fix: null }])
  assert.equal(seen(r.element), false)
})

test('it goes when nothing is failed, and hands on the focus only if it had it', () => {
  const away = setUp()
  away.outside.focus()
  away.next([ok])
  assert.deepEqual([seen(away.element), away.gone()], [false, 0])

  const inside = setUp()
  inside.open()
  inside.button('Download').focus()
  inside.next([ok])
  assert.deepEqual([seen(inside.element), inside.gone()], [false, 1])
  inside.next([ok, path])
  assert.equal(inside.toggle().getAttribute('aria-expanded'), 'false', 'it comes back closed')
})

test('when one row goes and others stay, its button’s focus goes to the toggle', () => {
  const r = setUp()
  r.open()
  r.button('Download').focus()
  r.next([ok, path])
  assert.equal(fake.document.activeElement, r.toggle())
})

test('health leaving ok hides it, for the full Setup to take its place', () => {
  const r = setUp()
  r.open()
  r.toggle().focus()
  r.next([ok, path], 'blocked')
  assert.deepEqual([seen(r.element), r.gone()], [false, 1])
})

test('a refusal shows under its row', async () => {
  const r = setUp()
  r.open()
  press(r.button('Download'))
  await r.answer(fail('backend_failed', 'Could not download.'))
  assert.deepEqual(read(r.element, 'pk-refused'), ['Could not download.'])
  press(r.button('Download'))
  await r.answer(done(null))
  assert.deepEqual(read(r.element, 'pk-refused'), [])
})

test('without contact every button is off and does nothing', () => {
  const r = setUp()
  r.open()
  r.lose()
  for (const button of r.element.all((node) => node.tagName === 'button' && seen(node))) {
    assert.equal(off(button), true, button.textContent!)
    press(button)
  }
  assert.deepEqual([r.calls, r.toggle().getAttribute('aria-expanded')], [[], 'true'])
})
