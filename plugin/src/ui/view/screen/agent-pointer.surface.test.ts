// The agent's pointer on whole pages: the real surface and screen, a picture a test paints, and what
// the worker posts and the person presses.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { AgentAction, Space } from '../../../protocol.ts'
import { fail } from '../../core/result.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { press, read, withClass } from '../../testing/fake-surface.ts'
import { frame } from '../../testing/frames.ts'
import { panelPage } from '../../testing/panel-page.ts'
import { agentLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { tabPage } from '../../testing/tab-page.ts'
import { LOST, TAKE_CONTROL } from '../words.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const click: AgentAction = { seq: 1, at: 1000, kind: 'click', x: 0.5, y: 0.5 }
const SPACES = [space('app'), space('web')]
/** The Snapshot's computers with `app` changed. */
const withApp = (over: Partial<Space>) => ({ spaces: [space('app', over), space('web')] })

async function on<M extends typeof panelPage | typeof tabPage>(make: M, { painted = true } = {}) {
  const page: Awaited<ReturnType<M>> = await (make as any)(fake.document, snapshot(1, { spaces: SPACES, running: { count: 2, max: 3 } }))
  let seq = 0
  const paint = () => page.post('viewer.frame', frame(++seq, { viewerId: 'v1', codec: 'jpeg', key: true }))
  if (painted) await paint()
  return {
    ...page,
    paint,
    act: (viewerId = 'v1') => page.post('viewer.agent', { viewerId, actions: [click] }),
    pointer: () => withClass(page.body, 'pk-agent').length === 1
  }
}

for (const [kind, make] of [['panel', panelPage], ['tab', tabPage]] as const) {
  test(`the ${kind} draws what the agent does on the picture`, async () => {
    const page = await on(make)
    assert.equal(page.pointer(), false)
    await page.act()
    assert.equal(page.pointer(), true)
    assert.deepEqual(read(page.body, 'pk-agent-pill'), ['Click'])
  })
}

test('actions before the first picture is painted show nothing, then or once it is', async () => {
  const page = await on(panelPage, { painted: false })
  await page.act()
  assert.equal(page.pointer(), false)
  await page.paint()
  assert.equal(page.pointer(), false)
  await page.act()
  assert.equal(page.pointer(), true)
})

test('actions for another viewer, or to a hidden page, show nothing', async () => {
  const page = await on(panelPage)
  await page.act('v9')
  assert.equal(page.pointer(), false)
  Object.assign(fake.document, { visibilityState: 'hidden' })
  await page.act()
  Object.assign(fake.document, { visibilityState: 'visible' })
  await page.next({})
  assert.equal(page.pointer(), false)
  await page.act()
  assert.equal(page.pointer(), true)
})

test('Take Control hides it at the press, before any answer, and a refused take brings nothing back', async () => {
  const page = await on(panelPage)
  await page.act()
  assert.equal(page.pointer(), true)
  press(page.button(TAKE_CONTROL))
  await page.clock.advance(0)
  assert.deepEqual(page.calls.map(([name]) => name), ['lease.take'])
  assert.equal(page.pointer(), false)
  await page.act()
  assert.equal(page.pointer(), false)

  await page.answer(fail('backend_failed', 'Not now.'))
  assert.equal(page.pointer(), false)
  await page.act()
  assert.equal(page.pointer(), true)
})

test('it goes when the person has control, and after the hand back waits for the next action', async () => {
  const page = await on(panelPage)
  await page.act()
  assert.equal(page.pointer(), true)
  await page.next(withApp({ lease: humanLease(2) }))
  assert.equal(page.pointer(), false)
  await page.act()
  assert.equal(page.pointer(), false)

  await page.next(withApp({ lease: agentLease(3) }))
  assert.equal(page.pointer(), false)
  await page.act()
  assert.equal(page.pointer(), true)
})

/** Each thing a Snapshot says that takes it away. */
const GONE: Record<string, Parameters<Awaited<ReturnType<typeof on>>['next']>[0]> = {
  'a pause': withApp({ status: { kind: 'suspended', why: 'person' } }),
  'a stop': withApp({ status: { kind: 'stopped' } }),
  'pasokon not ready': { health: { state: 'blocked', checks: [] } }
}

for (const [what, change] of Object.entries(GONE)) {
  test(`${what} takes it away, and it waits for the next action`, async () => {
    const page = await on(panelPage)
    await page.act()
    assert.equal(page.pointer(), true)
    await page.next(change)
    assert.equal(page.pointer(), false)
    await page.act()
    assert.equal(page.pointer(), false)

    await page.next({ spaces: SPACES, health: { state: 'ok', checks: [] } })
    await page.paint()
    assert.equal(page.pointer(), false)
    await page.act()
    assert.equal(page.pointer(), true)
  })
}

test('lost contact takes it away, and it waits for the next action', async () => {
  const page = await on(panelPage)
  await page.act()
  assert.equal(page.pointer(), true)
  page.offline(true)
  // Actions keep coming, so only the loss can take it away.
  for (let i = 0; i < 12; i++) {
    await page.act()
    await page.clock.advance(500)
  }
  assert.ok(read(page.body, 'pk-overlay-text').includes(LOST))
  assert.equal(page.pointer(), false)

  page.offline(false)
  await page.clock.advance(10_000)
  await page.paint()
  assert.ok(!read(page.body, 'pk-overlay-text').includes(LOST))
  assert.equal(page.pointer(), false)
  await page.act()
  assert.equal(page.pointer(), true)
})

test('another computer takes it away', async () => {
  const page = await on(panelPage)
  await page.act()
  assert.equal(page.pointer(), true)
  page.pick('web')
  await page.clock.advance(0)
  assert.equal(page.pointer(), false)
  await page.paint()
  assert.equal(page.pointer(), false)
})

test('a viewer that ends takes it away', async () => {
  const page = await on(panelPage)
  await page.act()
  assert.equal(page.pointer(), true)
  await page.post('viewer.ended', { viewerId: 'v1', why: 'displaced', message: 'Live in the full tab.' })
  assert.equal(page.pointer(), false)
  await page.act()
  assert.equal(page.pointer(), false)
})
