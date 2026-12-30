// What the menu does for a surface that shows Logs, or takes some refusals over.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { menuPage } from '../../testing/menu-page.ts'
import { space } from '../../testing/snapshots.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())
const setUp = (options?: Parameters<typeof menuPage>[1]) => menuPage(fake.document, options)

test('Logs is in More only for a surface that shows them, and names the Space it was pressed for', () => {
  assert.ok(!setUp().labels().includes('Logs'))
  const asked: string[] = []
  const menu = setUp({ onLogs: (spaceId) => void asked.push(spaceId) })
  menu.choose('Logs')
  assert.deepEqual([asked, menu.ran()], [['app'], []])
  menu.surface.store.lost = true
  menu.made.update(space('app'))
  menu.choose('Logs')
  assert.deepEqual(asked, ['app'])
})

const paused = () => space('app', { status: { kind: 'suspended', why: 'person' } })

test('a surface can take a refusal over; one it leaves is said by the menu as before', async () => {
  const offered: [string, string, string][] = []
  const menu = setUp({
    on: paused(),
    onRefused: (spaceId, op, error) => {
      offered.push([spaceId, op, error.code])
      return error.code === 'space_limit_reached'
    }
  })
  menu.choose('Resume')
  await menu.answer(fail('space_limit_reached', 'Full.'))
  assert.deepEqual([offered, menu.failure.textContent], [[['app', 'resume', 'space_limit_reached']], ''])
  menu.choose('Resume')
  await menu.answer(fail('backend_failed', 'Broke.'))
  assert.equal(menu.failure.textContent, 'Broke.')
  assert.equal(offered.length, 2)
})

test('a refused Restart and a refused Reset are offered too, Reset after its question', async () => {
  const offered: string[] = []
  // A failed computer can be restarted and reset, and asks for no viewer address first.
  const on = space('app', { status: { kind: 'failed', message: 'x' } })
  const menu = setUp({ on, onRefused: (_spaceId, op, error) => (offered.push(`${op} ${error.code}`), true) })
  menu.choose('Restart')
  await menu.answer(fail('not_enough_memory', 'Short.'))
  menu.choose('Reset…')
  menu.say(true)
  await menu.answer(fail('space_limit_reached', 'Full.'))
  assert.deepEqual(offered, ['restart not_enough_memory', 'reset space_limit_reached'])
  assert.equal(menu.failure.textContent, '')
})

test('a refusal that another press has overtaken is offered to nobody', async () => {
  const offered: string[] = []
  const menu = setUp({ on: paused(), onRefused: (_spaceId, op) => (offered.push(op), true) })
  menu.choose('Resume')
  await menu.made.press('app', Promise.resolve(done(null)))
  await menu.answer(fail('space_limit_reached', 'Full.'))
  assert.deepEqual(offered, [])
})
