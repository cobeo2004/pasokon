// A remote computer's More menu, which may have nothing in it.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { SpaceStatus } from '../../../protocol.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { remoteSpace, space } from '../../testing/snapshots.ts'
import { menuPage } from '../../testing/menu-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const STATES: SpaceStatus[] = [
  { kind: 'running' },
  { kind: 'busy', op: 'starting' },
  { kind: 'failed', message: 'The computer is not answering.' }
]

for (const remove of [true, false]) {
  const surface = remove ? 'the sidebar' : 'the tab'

  test(`in ${surface}, opening a remote computer's More asks for no external viewer, in any state`, () => {
    for (const status of STATES) {
      const menu = menuPage(fake.document, { remove, on: remoteSpace('far', { status }), onLogs: () => {} })
      menu.button.click()
      menu.button.dispatch('keydown', { key: 'ArrowDown' })
      menu.made.update(remoteSpace('far', { status }))
      assert.deepEqual(menu.calls, [], status.kind)
      assert.deepEqual(menu.labels(), remove ? ['Remove…'] : [], status.kind)
      assert.equal(menu.menu.hidden, !remove, status.kind)
    }
  })
}

test('a menu with nothing in it is hidden, button and all, and a Docker computer brings it back', () => {
  const menu = menuPage(fake.document, { remove: false, on: space('app') })
  assert.equal(menu.menu.hidden, false)
  menu.made.update(remoteSpace('far'))
  assert.equal(menu.menu.hidden, true)
  menu.made.update(space('app'))
  assert.equal(menu.menu.hidden, false)
})

test('with no computer on show the menu stays as it was', () => {
  const menu = menuPage(fake.document, { remove: false, on: null })
  assert.equal(menu.menu.hidden, false)
  menu.made.update(remoteSpace('far'))
  menu.made.update(null)
  assert.equal(menu.menu.hidden, false)
})

test('Remove… asks whether to take it out of pasokon, and yes sends delete', () => {
  const menu = menuPage(fake.document, { on: remoteSpace('far') })
  menu.choose('Remove…')
  assert.equal(menu.asked(), 'This removes it from pasokon. The remote computer keeps running.')
  menu.say(true)
  assert.deepEqual(menu.ran(), [{ spaceId: 'far', op: 'delete' }])
})
