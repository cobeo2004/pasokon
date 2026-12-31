// Where the focus goes as the No room list closes with the focus in it.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { press } from '../../testing/fake-surface.ts'
import { app, bot, roomPage, web } from '../../testing/room-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/** The list, opened from `outside` while `app` is on show, with the focus on its heading. */
function opened() {
  const r = roomPage(fake.document)
  const surface = r.surface as unknown as { space: { id: string } | null }
  surface.space = { id: 'app' }
  r.outside.focus()
  r.refuseStart()
  assert.ok(fake.document.activeElement === r.heading())
  return { ...r, show: (id: string) => void (surface.space = { id }) }
}

test('Close on the computer it opened on gives the focus back to what opened it', () => {
  const r = opened()
  press(r.button('Close'))
  assert.ok(fake.document.activeElement === r.outside)
  assert.equal(r.elsewhere(), 0)
})

test('Close with another computer on show does not', () => {
  const r = opened()
  r.show('web')
  press(r.button('Close'))
  assert.ok(fake.document.activeElement !== r.outside)
  assert.equal(r.elsewhere(), 1)
})

test('nor does a list that closes by itself, on the same computer or another', () => {
  for (const next of ['app', 'web']) {
    const r = opened()
    r.show(next)
    r.next([{ ...app, status: { kind: 'running' } }, web, bot])
    assert.ok(fake.document.activeElement !== r.outside, next)
    assert.equal(r.elsewhere(), 1, next)
  }
})
