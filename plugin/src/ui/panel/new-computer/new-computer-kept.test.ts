// What the New computer form keeps and what it drops: after a refusal, on leaving, and across Snapshots.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Snapshot } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, press, seen, withClass } from '../../testing/fake-surface.ts'
import { formPage } from '../../testing/form-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const TOKEN = 'sk-secret-123'

const setUp = (options?: Parameters<typeof formPage>[1]) => formPage(fake.document, options)

test('a refusal leaves the name and the address, shows why, and asks for a remote token again', async () => {
  const r = setUp()
  r.open()
  r.choose('remote')
  r.fill('Box', 'https://box.example', TOKEN)
  press(r.button('Create'))
  await r.answer(fail('invalid_input', 'That address did not answer.'))
  assert.equal(seen(r.form()), true)
  assert.deepEqual([r.name().value, r.address().value, r.token().value], ['Box', 'https://box.example', ''])
  assert.deepEqual(r.refusal(), ['That address did not answer. Enter the token again.'])
  assert.deepEqual(r.said, [
    'Connecting… This can take up to 40 seconds.',
    'That address did not answer. Enter the token again.'
  ])
  r.choose('docker')
  press(r.button('Create'))
  assert.deepEqual(r.refusal(), [])
  await r.answer(fail('backend_failed', 'Docker broke.'))
  assert.deepEqual(r.refusal(), ['Docker broke.'])
})

test('a refusal for room is offered to whoever lists what to stop, and shown in the form too', async () => {
  for (const takes of [true, false]) {
    const r = setUp({ takes })
    r.open()
    r.fill('Bot')
    press(r.button('Create'))
    await r.answer(fail('space_limit_reached', 'Three are running.'))
    assert.deepEqual(r.refusals.map((error) => error.code), ['space_limit_reached'])
    assert.deepEqual(r.refusal(), ['Three are running.'])
    // What lists them is heard by itself.
    assert.deepEqual(r.said, takes ? [] : ['Three are running.'])
  }
})

test('Cancel and Escape close it and clear the token; the answer to a cancelled form does nothing', async () => {
  for (const cancel of ['button', 'Escape']) {
    const r = setUp()
    r.open()
    r.choose('remote')
    r.fill('Box', 'https://box.example', TOKEN)
    if (cancel === 'button') press(r.button('Cancel'))
    else assert.equal(r.key('Escape', r.token()).defaultPrevented, true)
    assert.equal(seen(r.form()), false)
    assert.equal(r.token().value, '')
    assert.equal(fake.document.activeElement, r.button('New computer'))
    assert.deepEqual(r.calls, [])
  }
  const r = setUp()
  r.open()
  r.fill('Bot')
  press(r.button('Create'))
  press(r.button('Cancel'))
  await r.answer(done({ spaceId: 's1' }))
  assert.deepEqual(r.started, [])
})

test('choosing Docker clears the token', () => {
  const r = setUp()
  r.open()
  r.choose('remote')
  r.fill('Box', 'https://box.example', TOKEN)
  r.choose('docker')
  assert.equal(r.token().value, '')
})

test('a Snapshot keeps the form, what is typed and the focus, even when health goes', () => {
  const r = setUp()
  r.open()
  r.fill('Half typ')
  r.name().focus()
  r.next({ spaces: [] })
  assert.deepEqual([seen(r.form()), r.name().value, fake.document.activeElement], [true, 'Half typ', r.name()])
  r.next({ health: { state: 'blocked', checks: [] } })
  assert.deepEqual([seen(r.form()), r.name().value], [true, 'Half typ'])
  assert.equal(off(r.button('Create')), true)
  press(r.button('Create'))
  assert.deepEqual(r.calls, [])
})

test('without contact every button is off, and neither Escape nor Enter does anything', () => {
  const closed = setUp()
  closed.lose()
  assert.equal(off(closed.button('New computer')), true)
  press(closed.button('New computer'))
  assert.equal(seen(closed.form()), false)
  const r = setUp()
  r.open()
  r.fill('Bot')
  r.lose()
  for (const label of ['Create', 'Cancel']) {
    assert.equal(off(r.button(label)), true, label)
    press(r.button(label))
  }
  r.key('Escape', r.name())
  r.key('Enter', r.name())
  assert.deepEqual([seen(r.form()), r.calls.length], [true, 0])
})

test('the muted line and fields have labels', () => {
  const r = setUp()
  r.open()
  assert.deepEqual(withClass(r.element, 'pk-label').map((node) => [node.htmlFor, node.textContent]), [['pk-new-name', 'Name']])
})
