// The 3 s in which the sidebar stays as it is after pasokon stops being ready: a restart of the
// service takes about that long.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { HealthCheck, Snapshot, Space } from '../../protocol.ts'
import { done } from '../core/result.ts'
import { useFakeDocument, type FakeElement } from '../testing/fake-dom.ts'
import { buttons, off, press, read, seen, withClass } from '../testing/fake-surface.ts'
import { panelPage } from '../testing/panel-page.ts'
import { snapshot, space } from '../testing/snapshots.ts'
import { CHECKING } from '../view/words.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

type Page = Awaited<ReturnType<typeof panelPage>>

const APP = { id: 'ws-app', name: 'app', local: true }
const app = space('app', { workspace: { id: 'ws-app', name: 'app' } })
const stopped = space('web', { workspace: null, status: { kind: 'stopped' } })
const failed = (id: HealthCheck['id'], title: string): HealthCheck => ({
  id,
  title,
  status: 'failed',
  detail: 'Not there.',
  fix: null,
  progress: null
})
const health = (state: Snapshot['health']['state'], checks: HealthCheck[] = []) => ({ health: { state, checks } })

const on = (spaces: Space[] = [app], over: Partial<Snapshot> = {}) =>
  panelPage(fake.document, snapshot(1, { spaces, focused: APP, ...over }))
const focus = () => fake.document.activeElement
const picture = (page: Page) => withClass(page.body, 'pk-canvas')[0]!
const setupUp = (page: Page) => page.part('pk-setup') !== undefined
const overlay = (page: Page) => read(page.body, 'pk-overlay-text')
const inPicture = (page: Page) => page.part('pk-screen').all((node: FakeElement) => node.tagName === 'button' && seen(node))

test('pasokon back within 2.5 s: Setup never shows, and the same picture keeps the focus', async () => {
  const page = await on()
  const canvas = picture(page)
  canvas.focus()
  for (const state of ['blocked', 'checking'] as const) {
    await page.next(health(state))
    assert.equal(setupUp(page), false)
    assert.ok(picture(page) === canvas)
    assert.ok(focus() === canvas)
    assert.equal(page.shown(), 'app')
    assert.deepEqual(overlay(page), [CHECKING])
    assert.equal(withClass(page.body, 'pk-view--dim').length, 1)
    assert.equal(inPicture(page).length, 0)
    await page.clock.advance(1_200)
  }
  await page.next(health('ok'))
  await page.clock.advance(10_000)
  assert.equal(setupUp(page), false)
  assert.ok(picture(page) === canvas)
  assert.ok(focus() === canvas)
  assert.ok(overlay(page)[0] !== CHECKING)
})

test('pasokon still not ready at 3 s: Setup shows, and the focus leaves the hidden picture', async () => {
  const page = await on()
  picture(page).focus()
  await page.next(health('blocked'))
  await page.clock.advance(2_999)
  assert.equal(setupUp(page), false)
  await page.clock.advance(1)
  assert.equal(setupUp(page), true)
  assert.equal(page.shown(), null)
  assert.ok(focus() === fake.document.body)
  await page.next(health('ok'))
  assert.equal(setupUp(page), false)
})

test('a question is withdrawn at once, and the focus goes to the name that stays', async () => {
  const page = await on([{ ...app, status: { kind: 'suspended', why: 'person' } }])
  press(page.button('Stop', page.part('pk-screen')))
  assert.equal(buttons(page.part('pk-screen'), 'Cancel').length, 1)
  await page.next(health('blocked'))
  assert.equal(buttons(page.body, 'Cancel').length, 0)
  assert.equal(setupUp(page), false)
  assert.equal(focus()!.textContent, 'app')
  assert.deepEqual(overlay(page), [CHECKING])
})

test('New computer and Start one stay, Start one and Create off, until Setup takes over', async () => {
  const page = await on([stopped])
  await page.next(health('blocked'))
  const start = page.button('Start one')
  assert.equal(off(start), true)
  press(start)
  press(page.button('New computer'))
  assert.equal(off(page.button('Create')), true)
  press(page.button('Cancel', page.part('pk-new')))
  assert.equal(seen(page.button('New computer')), true)
  assert.deepEqual(page.calls, [])
  await page.clock.advance(3_000)
  assert.equal(setupUp(page), true)
  assert.equal(buttons(page.body, 'Start one').length, 0)
  assert.equal(buttons(page.body, 'New computer').length, 0)
})

test('an open list of fixes stays as it was, without the service in it', async () => {
  const image = failed('image', 'Desktop image')
  const page = await on([app], health('ok', [image]))
  press(page.button('1 thing needs fixing'))
  const list = () => read(page.part('pk-fixes'), 'pk-check-title')
  assert.deepEqual(list(), ['Desktop image'])
  await page.next(health('blocked', [failed('sidecar', 'pasokon sidecar'), image]))
  await page.clock.advance(1_000)
  await page.next(health('checking', [failed('sidecar', 'pasokon sidecar'), image]))
  assert.deepEqual(list(), ['Desktop image'])
  assert.equal(setupUp(page), false)
  await page.clock.advance(2_000)
  assert.equal(setupUp(page), true)
  assert.equal(page.part('pk-fixes'), undefined)
})

const restart: HealthCheck = {
  id: 'sidecar',
  title: 'pasokon sidecar',
  status: 'failed',
  detail: 'A new pasokon program is installed. Restart the service to use it. Agents and people working now are interrupted for a moment.',
  fix: { kind: 'action', label: 'Restart service' },
  progress: null
}
const restarting: HealthCheck = { ...restart, status: 'checking', detail: '' }

for (const order of ['the answer first', 'health first']) {
  test(`a restart pressed in the list is sent once: pasokon settles with the list as it was, all off (${order})`, async () => {
    const page = await on([app], health('ok', [restart]))
    press(page.button('1 thing needs fixing'))
    const list = () => page.part('pk-fixes')
    const rows = () => ['pk-check-word', 'pk-check-title', 'pk-check-detail'].map((name) => read(list(), name))
    const before = [['Needs fixing'], ['pasokon sidecar'], [restart.detail]]
    assert.deepEqual(rows(), before)
    const button = page.button('Restart service')
    press(button)
    assert.deepEqual(page.calls, [['setup.run', { check: 'sidecar' }]])
    if (order === 'the answer first') await page.answer(done(null))
    await page.next(health('checking', [restarting]))
    if (order === 'health first') await page.answer(done(null))
    assert.deepEqual(rows(), before)
    assert.equal(setupUp(page), false)
    assert.ok(focus() === button)
    const again = page.button('Check again')
    assert.deepEqual([off(button), off(again)], [true, true])
    press(button)
    press(again)
    assert.equal(page.calls.length, 1)

    await page.clock.advance(2_000)
    button.focus()
    await page.next(health('ok'))
    assert.equal(list(), undefined, 'nothing is left to fix')
    assert.equal(focus()!.textContent, 'Computers')
  })
}

test('another computer on show as pasokon stops being ready rests the focus on its name, which Setup then takes', async () => {
  const docs = space('docs', { workspace: { id: 'ws-docs', name: 'docs' } })
  const page = await on([app, docs])
  page.button('Take Control').focus()
  await page.next({ ...health('blocked'), focused: { id: 'ws-docs', name: 'docs', local: true } })
  assert.equal(focus()!.textContent, 'docs')
  await page.clock.advance(3_000)
  assert.equal(setupUp(page), true)
  assert.ok(focus() === fake.document.body)
})
