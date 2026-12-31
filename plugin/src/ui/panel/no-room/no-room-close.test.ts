// Where the focus goes as the No room list closes with the focus in it.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { press } from '../../testing/fake-surface.ts'
import { app, bot, roomPage, short, web } from '../../testing/room-page.ts'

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

test('Close goes back into the refused New computer form, though another computer is on show', () => {
  for (const inside of [true, false]) {
    const r = roomPage(fake.document)
    const surface = r.surface as unknown as { space: { id: string } | null }
    surface.space = { id: 'app' }
    const form = fake.document.createElement('form')
    const create = fake.document.createElement('button')
    if (inside) form.append(create)
    fake.document.body.append(form, ...(inside ? [] : [create]))
    create.focus()
    r.made.offer({ kind: 'form' }, short, { form: form as unknown as Element })
    surface.space = { id: 'web' }
    press(r.button('Close'))
    assert.equal(fake.document.activeElement === create, inside, `inside the form: ${inside}`)
    assert.equal(r.elsewhere(), inside ? 0 : 1)
  }
})
