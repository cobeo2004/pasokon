// The panel never leaves a computer the person controls: one just made or re-attached is only said.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Lease, Orphan } from '../../../protocol.ts'
import { done } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, press } from '../../testing/fake-surface.ts'
import { agentLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { createLeftOver } from '../left-over/left-over.ts'
import { createNewComputer } from '../new-computer/new-computer.ts'
import { createShowWish } from './show-wish.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const orphan: Orphan = { runtimeId: 'r1', backend: 'docker', label: 'pasokon-old', createdAt: null, running: true, workspaceName: null }
const SAID = [[], ['Scratch is ready to show.']]
const SHOWN = [['new'], []]

/** A panel with `app` on show, and a wish for what its parts make. */
function setUp() {
  const host = fakeSurface(fake.document, snapshot(1, { spaces: [space('app')], orphans: [orphan] }))
  const on = { id: 'app', lease: agentLease(1) as Lease, busy: null as 'taking' | null }
  const shown: string[] = []
  const said: string[] = []
  const surface = Object.defineProperties(host.surface as object, {
    space: { get: () => space(on.id, { lease: on.lease }) },
    busy: { get: () => on.busy },
    show: { value: (id: string) => void shown.push(id) }
  }) as Surface
  const wish = createShowWish(surface, { say: (text) => void said.push(text) })
  return {
    ...host,
    surface,
    wish,
    on,
    /** What was shown, and what was said. */
    did: () => [shown, said],
    /** The next Snapshot holds the new computer, and the panel draws it, twice. */
    arrive() {
      host.store.snapshot = snapshot(2, { spaces: [space('app'), space('new', { name: 'Scratch' })] })
      wish.check()
      wish.check()
    }
  }
}
type Panel = ReturnType<typeof setUp>

function place(part: { element: HTMLElement; update(): void }): FakeElement {
  const element = part.element as unknown as FakeElement
  fake.document.body.append(element)
  part.update()
  return element
}

async function newComputer({ surface, wish, answer }: Panel) {
  const form = place(createNewComputer(surface, { onStarted: wish.want, onRefused: () => false, say: () => {}, unsay: () => {} }))
  press(buttons(form, 'New computer')[0]!)
  form.all((node) => node.id === 'pk-new-name')[0]!.value = 'Scratch'
  press(buttons(form, 'Create')[0]!)
  await answer(done({ spaceId: 'new' }))
}

async function reattach({ surface, wish, answer }: Panel) {
  const list = place(createLeftOver(surface, { onAttach: wish.ask, onGone: () => {}, say: () => {} }))
  press(buttons(list, 'Re-attach')[0]!)
  await answer(done({ spaceId: 'new' }))
}

for (const [how, start] of [['New computer', newComputer], ['Re-attach', reattach]] as const) {
  test(`${how} with control held before the press: it is said once, and not shown`, async () => {
    const panel = setUp()
    panel.on.lease = humanLease(2)
    await start(panel)
    panel.arrive()
    assert.deepEqual(panel.did(), SAID)
  })

  test(`${how}, then control taken while it is waited for: it is said once, and not shown`, async () => {
    const panel = setUp()
    await start(panel)
    panel.wish.check()
    panel.on.lease = humanLease(2)
    panel.wish.check()
    panel.arrive()
    assert.deepEqual(panel.did(), SAID)
  })

  test(`${how} with no control held: it is shown, and nothing is said`, async () => {
    const panel = setUp()
    await start(panel)
    panel.arrive()
    assert.deepEqual(panel.did(), SHOWN)
  })
}

test('a Take Control on its way is waited for: given, it is said; not given, it is shown', async () => {
  for (const [lease, then] of [[humanLease(2), SAID], [agentLease(1), SHOWN]] as const) {
    const panel = setUp()
    await newComputer(panel)
    panel.on.busy = 'taking'
    panel.arrive()
    assert.deepEqual(panel.did(), [[], []])
    panel.on.busy = null
    panel.on.lease = lease
    panel.wish.check()
    assert.deepEqual(panel.did(), then)
  }
})

test('control handed back before it arrives counts for nothing', async () => {
  const panel = setUp()
  panel.on.lease = humanLease(2)
  await newComputer(panel)
  panel.on.lease = agentLease(3)
  panel.arrive()
  assert.deepEqual(panel.did(), SHOWN)
})

test('one already on show is not said to be ready, whoever controls it', async () => {
  const panel = setUp()
  await newComputer(panel)
  panel.on.id = 'new'
  panel.on.lease = humanLease(2)
  panel.arrive()
  assert.deepEqual(panel.did(), SHOWN)
})
