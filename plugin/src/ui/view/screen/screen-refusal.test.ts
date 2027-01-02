// The refusal kept under the picture: how long it stays, and the one that is never said.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Space, SpaceStatus } from '../../../protocol.ts'
import { fail } from '../../core/result.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { press, seen } from '../../testing/fake-surface.ts'
import { panelPage } from '../../testing/panel-page.ts'
import { remoteSpace, snapshot, space } from '../../testing/snapshots.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const REFUSAL = 'Could not ask it.'
const failed = (message: string): SpaceStatus => ({ kind: 'failed', message })
const DOWN = failed('The computer is not answering.')
const far = (status: SpaceStatus) => remoteSpace('app', { status })
const web = space('web')

/** The sidebar with this computer on show and a running one beside it. */
async function onShow(first: Space) {
  const page = await panelPage(fake.document, snapshot(1, { spaces: [first, web] }))
  page.pick('app')
  const line = () => page.part('pk-overlay').all((node) => node.className === 'pk-error' && node.getAttribute('role') === 'alert')[0]!
  return {
    ...page,
    /** The refusal under the picture, or '' while there is none. */
    said: () => (seen(line()) ? line().textContent : ''),
    becomes: (next: Space | null) => page.next({ spaces: next ? [next, web] : [web] }),
    async refused(label: string, code = 'backend_failed') {
      press(page.button(label, page.part('pk-overlay')))
      await page.answer(fail(code as 'backend_failed', REFUSAL))
    }
  }
}

test('a refusal stays while the status it was refused in does', async () => {
  const page = await onShow(far(DOWN))
  await page.refused('Connect again')
  await page.becomes(far(DOWN))
  assert.equal(page.said(), REFUSAL)
})

const CHANGES: [string, Space | null][] = [
  ['another kind', far({ kind: 'running' })],
  ['another message', far(failed('The computer refused the token.'))],
  ['no such computer', null]
]

for (const [what, between] of CHANGES) {
  for (const watched of [true, false]) {
    test(`a Snapshot with ${what} forgets the refusal, ${watched ? 'on show' : 'not on show'}: it does not come back`, async () => {
      const page = await onShow(far(DOWN))
      await page.refused('Connect again')
      if (!watched) page.pick('web')
      await page.becomes(between)
      await page.becomes(far(DOWN))
      page.pick('app')
      await page.post('none', null)
      assert.deepEqual([page.shown(), page.said()], ['app', ''])
    })
  }
}

test('the status it was refused in is the one when the refusal arrived, not when it was asked', async () => {
  const other = far(failed('The computer refused the token.'))
  const page = await onShow(far(DOWN))
  press(page.button('Connect again', page.part('pk-overlay')))
  await page.becomes(other)
  await page.answer(fail('backend_failed', REFUSAL))
  assert.equal(page.said(), REFUSAL)
  await page.becomes(far(DOWN))
  assert.equal(page.said(), '')
})

test('space_busy is not said for the start of a remote computer: it is already happening', async () => {
  const page = await onShow(far(DOWN))
  await page.refused('Connect again', 'space_busy')
  assert.equal(page.said(), '')
  await page.clock.advance(1000)
  assert.ok(page.button('Connect again', page.part('pk-overlay')))
})

test('space_busy is still said for a Docker one', async () => {
  const page = await onShow(space('app', { status: { kind: 'stopped' } }))
  await page.refused('Start', 'space_busy')
  assert.equal(page.said(), REFUSAL)
})

const docker = (status: SpaceStatus) => space('app', { status })
const STOPPED: SpaceStatus = { kind: 'stopped' }

/** Start is pressed, and the refusal arrives while the Snapshot still says busy. */
async function refusedWhileBusy() {
  const page = await onShow(docker(STOPPED))
  press(page.button('Start', page.part('pk-overlay')))
  await page.becomes(docker({ kind: 'busy', op: 'starting' }))
  await page.answer(fail('backend_failed', REFUSAL))
  return page
}

test('a refusal that arrives while the computer is busy is not said over it', async () => {
  const page = await refusedWhileBusy()
  assert.equal(page.said(), '')
})

test('the first status that is not busy is the one it was refused in, until the next change', async () => {
  const page = await refusedWhileBusy()
  for (let i = 0; i < 2; i++) {
    await page.becomes(docker(STOPPED))
    assert.equal(page.said(), REFUSAL)
  }
  await page.becomes(docker(failed('It broke.')))
  await page.becomes(docker(STOPPED))
  assert.equal(page.said(), '')
})

test('if that first status is running, it is forgotten at once: what was asked has happened', async () => {
  const page = await refusedWhileBusy()
  await page.becomes(docker({ kind: 'running' }))
  assert.equal(page.said(), '')
  await page.becomes(docker(STOPPED))
  assert.equal(page.said(), '')
})

test('a computer that goes while it was busy takes the refusal with it', async () => {
  const page = await refusedWhileBusy()
  await page.becomes(null)
  await page.becomes(docker(STOPPED))
  page.pick('app')
  await page.post('none', null)
  assert.equal(page.said(), '')
})

test('space_busy that arrives while another operation can be seen is not said after it either', async () => {
  const page = await onShow(docker({ kind: 'suspended', why: 'person' }))
  press(page.button('Resume', page.part('pk-overlay')))
  await page.becomes(docker({ kind: 'busy', op: 'stopping' }))
  await page.answer(fail('space_busy', REFUSAL))
  assert.equal(page.said(), '')
  await page.becomes(docker(STOPPED))
  assert.equal(page.said(), '')
})

test('a request that fails after the Snapshot says running is not said', async () => {
  const page = await onShow(docker(STOPPED))
  press(page.button('Start', page.part('pk-overlay')))
  await page.becomes(docker({ kind: 'running' }))
  await page.answer(fail('backend_failed', REFUSAL))
  assert.equal(page.said(), '')
  await page.becomes(docker(STOPPED))
  assert.equal(page.said(), '')
})

test('a refused Stop is said though the computer runs by then: it was not to', async () => {
  const page = await onShow(space('app', { status: { kind: 'suspended', why: 'person' } }))
  press(page.button('Stop', page.part('pk-overlay')))
  press(page.body.all((node) => node.className === 'pk-confirm' && seen(node))[0]!.all((node) => node.textContent === 'Stop')[0]!)
  await page.becomes(space('app', { status: { kind: 'running' } }))
  await page.answer(fail('backend_failed', REFUSAL))
  assert.ok(page.body.textContent!.includes(REFUSAL))
})
