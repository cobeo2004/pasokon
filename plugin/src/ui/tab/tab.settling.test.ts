// The 3 s in which the full tab's picture says only that it is checking.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Snapshot } from '../../protocol.ts'
import { useFakeDocument } from '../testing/fake-dom.ts'
import { read, withClass } from '../testing/fake-surface.ts'
import { snapshot, space } from '../testing/snapshots.ts'
import { tabPage } from '../testing/tab-page.ts'
import { CHECKING, FIX_IN_SIDEBAR, NOT_READY } from '../view/words.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const health = (state: Snapshot['health']['state']) => ({ health: { state, checks: [] } })

test('pasokon stops being ready: the picture is dimmed and checking for 3 s, then says so', async () => {
  const page = await tabPage(fake.document, snapshot(1, { spaces: [space('app')] }))
  const overlay = () => read(page.body, 'pk-overlay-text')
  const canvas = withClass(page.body, 'pk-canvas')[0]!
  canvas.focus()
  await page.next(health('blocked'))
  assert.deepEqual(overlay(), [CHECKING])
  assert.deepEqual(read(page.body, 'pk-overlay-detail'), [])
  assert.equal(withClass(page.body, 'pk-view--dim').length, 1)
  await page.clock.advance(2_999)
  assert.deepEqual(overlay(), [CHECKING])
  assert.ok(fake.document.activeElement === canvas)
  await page.clock.advance(1)
  assert.deepEqual(overlay(), [NOT_READY])
  assert.deepEqual(read(page.body, 'pk-overlay-detail'), [FIX_IN_SIDEBAR])
})
