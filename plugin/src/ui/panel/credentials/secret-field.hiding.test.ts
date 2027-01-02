// Every way a shown secret hides, for a value that was fetched, typed, or fetched and then changed,
// and an answer to Show that arrives after it. Every value here is made up.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { secretRig, type SecretOnPage, type SecretRig } from '../../testing/secret-rig.ts'

const SAVED = 'made-up-saved'
const TYPED = 'made-up-typed'
let page: ReturnType<typeof useFakeDocument>
let rig: SecretRig
beforeEach(() => ((page = useFakeDocument()), (rig = secretRig(page.document))))
afterEach(() => page.restore())

const ways: Record<string, (on: SecretOnPage) => unknown> = {
  Hide: ({ eye }) => rig.press(eye),
  '30 seconds': () => rig.clock.advance(30_000),
  'the page being hidden': () => ((page.document.visibilityState = 'hidden'), page.document.fire('visibilitychange')),
  'pagehide': () => page.document.defaultView.fire('pagehide'),
  'the window losing focus': () => page.document.defaultView.fire('blur'),
  'lost contact': ({ field }) => field.off(true, false),
  saving: ({ field }) => field.off(false, true)
}

const kinds = {
  fetched: { kept: '', async put(on: SecretOnPage) { rig.press(on.eye); await rig.answer(SAVED) } },
  typed: { kept: TYPED, async put(on: SecretOnPage) { rig.type(on.input(), TYPED); rig.press(on.eye) } },
  changed: {
    kept: `${SAVED}-more`,
    async put(on: SecretOnPage) {
      rig.press(on.eye)
      await rig.answer(SAVED)
      rig.type(on.input(), `${SAVED}-more`)
    }
  }
}

for (const [way, hide] of Object.entries(ways)) {
  for (const [kind, { kept, put }] of Object.entries(kinds)) {
    test(`a ${kind} value is hidden by ${way}`, async () => {
      const on = rig.add()
      on.field.open(true)
      await put(on)
      assert.equal(on.input().type, 'text')
      await hide(on)
      assert.equal(on.input().type, 'password')
      assert.equal(on.input().value === kept, true, kind === 'fetched' ? 'it is taken out' : 'it stays, masked')
      assert.equal(rig.said.at(-1), 'Password hidden')
    })
  }

  test(`an answer to Show that arrives after ${way} is thrown away`, async () => {
    const on = rig.add()
    on.field.open(true)
    rig.press(on.eye)
    // Hide is not there yet to press.
    await (way === 'Hide' ? on.field.hide() : hide(on))
    await rig.answer(SAVED)
    assert.deepEqual([on.input().value, on.input().type, rig.said.includes('Password shown')], ['', 'password', false])
  })
}

test('opening the form again, for the same or another, empties the field', async () => {
  for (const [kind, { put }] of Object.entries(kinds)) {
    const on = rig.add()
    on.field.open(true)
    await put(on)
    const before = on.input()
    on.field.open(false)
    assert.deepEqual([before.value, on.input().value, on.input().type, on.input().placeholder], ['', '', 'password', ''], kind)
  }
})

test('an answer to Show that arrives after the form was left is thrown away', async () => {
  const on = rig.add()
  on.field.open(true)
  rig.press(on.eye)
  on.field.open(false)
  await rig.answer(SAVED)
  assert.equal(on.input().value, '')
})

test('the 30 seconds begin again with each change in that field', async () => {
  const on = rig.add()
  rig.type(on.input(), TYPED)
  rig.press(on.eye)
  await rig.clock.advance(29_999)
  rig.type(on.input(), `${TYPED}s`)
  await rig.clock.advance(29_999)
  assert.equal(on.input().type, 'text')
  await rig.clock.advance(1)
  assert.equal(on.input().type, 'password')
  assert.equal(rig.clock.pending(), 0)
})

test('a page that is still on show does not hide it', () => {
  const on = rig.add()
  rig.type(on.input(), TYPED)
  rig.press(on.eye)
  page.document.fire('visibilitychange')
  assert.equal(on.input().type, 'text')
})

test('Show on one hides the other, and says only that it is shown', async () => {
  const first = rig.add()
  const second = rig.add({ id: 'pk-totp', what: () => 'authenticator secret' })
  first.field.open(true)
  second.field.open(true)
  rig.press(first.eye)
  await rig.answer(SAVED)
  rig.press(second.eye)
  assert.deepEqual([first.input().type, first.input().value, first.eye.textContent], ['password', '', 'Show'])
  await rig.answer(SAVED)
  assert.deepEqual(rig.said, ['Password shown', 'Authenticator secret shown'])
})

test('a field that is hidden while it has the focus keeps it, unless the window lost it', async () => {
  const on = rig.add()
  on.field.open(true)
  for (const [focused, stays] of [[true, true], [false, false]] as const) {
    rig.press(on.eye)
    await rig.answer(SAVED)
    on.input().focus()
    page.document.hasFocus = () => focused
    await rig.clock.advance(30_000)
    assert.equal(page.document.activeElement === on.input(), stays)
    page.document.hasFocus = () => true
  }
})
