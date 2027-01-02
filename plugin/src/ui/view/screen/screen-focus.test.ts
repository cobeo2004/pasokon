// A button over the picture that had the focus and goes: the focus goes to the computer's name.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Space, SpaceStatus } from '../../../protocol.ts'
import { done } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { press } from '../../testing/fake-surface.ts'
import { panelPage } from '../../testing/panel-page.ts'
import { remoteSpace, snapshot, space } from '../../testing/snapshots.ts'
import { tabPage } from '../../testing/tab-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const APP = { id: 'ws-app', name: 'app' }
const focus = () => fake.document.activeElement
const app = (over: Partial<Space> = {}) => space('app', { workspace: APP, ...over })
const far = (status: SpaceStatus) => remoteSpace('app', { workspace: APP, status })

const PAGES = {
  'the sidebar': async (on: Space) => {
    const page = await panelPage(fake.document, snapshot(1, { spaces: [on], focused: { ...APP, local: true } }))
    const name = () => page.body.all((node) => node.className.includes('pk-heading'))[0]!
    return { ...page, name }
  },
  'the tab': async (on: Space) => tabPage(fake.document, snapshot(1, { spaces: [on] }))
}
/** What both pages' rigs have. */
type Page = Awaited<ReturnType<typeof tabPage>>

/** The button over the picture, pressed by a key: it has the focus. */
function pressed(page: Page, label: string): FakeElement {
  const button = page.button(label, page.part('pk-overlay'))
  press(button)
  return button
}

const failed: SpaceStatus = { kind: 'failed', message: 'It broke.' }
const busy = (op: 'starting' | 'restarting' | 'resuming'): SpaceStatus => ({ kind: 'busy', op })

/** [the button, the computer it is on, what a Snapshot brings once it is asked for] */
const ASKS: [string, Space, Space][] = [
  ['Connect again', far(failed), far(busy('starting'))],
  ['Restart', app({ status: failed }), app({ status: busy('restarting') })],
  ['Start', app({ status: { kind: 'stopped' } }), app({ status: busy('starting') })],
  ['Resume', app({ status: { kind: 'suspended', why: 'person' } }), app({ status: busy('resuming') })]
]

for (const [surface, open] of Object.entries(PAGES)) {
  for (const [label, before, after] of ASKS) {
    test(`${label} in ${surface}: the answer comes first, and the focus leaves the button as it goes`, async () => {
      const page = await open(before)
      const button = pressed(page, label)
      assert.ok(focus() === button, 'off while it waits, and it keeps the focus')
      await page.answer(done(null))
      assert.ok(focus() === button, 'the Snapshot has not changed, so the button stays')
      await page.next({ spaces: [after] })
      assert.ok(focus() === page.name())
    })

    test(`${label} in ${surface}: the Snapshot comes first`, async () => {
      const page = await open(before)
      pressed(page, label)
      await page.next({ spaces: [after] })
      assert.ok(focus() === page.name())
      await page.answer(done(null))
      assert.ok(focus() === page.name())
    })
  }

  test(`Show here in ${surface}: the button goes at once, and the focus goes to the name`, async () => {
    const page = await open(app())
    await page.post('viewer.ended', { viewerId: 'v1', why: 'displaced', message: 'Live elsewhere.' })
    pressed(page, 'Show here')
    await page.post('none', null)
    assert.ok(focus() === page.name())
  })

  test(`Try again in ${surface}: the button goes at once, and the focus goes to the name`, async () => {
    const page = await open(app())
    for (let failures = 0; failures < 2; failures++) {
      await page.post('viewer.ended', { viewerId: 'v1', why: 'stream_failed', message: 'No picture.' })
    }
    pressed(page, 'Try again')
    await page.post('none', null)
    assert.ok(focus() === page.name())
  })

  test(`in ${surface}, a button that goes as pasokon stops being ready leaves the focus on the name`, async () => {
    const page = await open(app({ status: failed }))
    page.button('Restart', page.part('pk-overlay')).focus()
    await page.next({ health: { state: 'blocked', checks: [] } })
    assert.ok(focus() === page.name())
  })

  test(`in ${surface}, a focus the person has moved elsewhere stays there`, async () => {
    const page = await open(app({ status: failed }))
    pressed(page, 'Restart')
    const elsewhere = fake.document.createElement('button')
    fake.document.body.append(elsewhere)
    elsewhere.focus()
    await page.next({ spaces: [app({ status: busy('restarting') })] })
    assert.ok(focus() === elsewhere)
  })

  test(`in ${surface}, the picture's own question takes the focus and gives it back to Stop`, async () => {
    const page = await open(app({ status: { kind: 'suspended', why: 'person' } }))
    const stop = pressed(page, 'Stop')
    await page.post('none', null)
    assert.equal(focus()!.textContent, 'Cancel')
    press(focus()!)
    await page.post('none', null)
    assert.ok(focus() === stop)
  })
}
