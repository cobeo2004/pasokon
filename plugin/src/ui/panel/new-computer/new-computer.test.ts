// The New computer form: opening it, what is wrong with it, and what Create sends.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Snapshot } from '../../../protocol.ts'
import { done } from '../../core/result.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { buttons, off, press, seen } from '../../testing/fake-surface.ts'
import { formPage } from '../../testing/form-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const TOKEN = 'sk-secret-123'

const setUp = (options?: Parameters<typeof formPage>[1]) => formPage(fake.document, options)

test('New computer opens the form in its place, with the focus on Name', () => {
  const r = setUp()
  assert.equal(seen(r.form()), false)
  r.open()
  assert.equal(seen(r.form()), true)
  assert.equal(buttons(r.element, 'New computer').length, 0)
  assert.equal(fake.document.activeElement, r.name())
  assert.equal(r.element.textContent!.includes('Not tied to a workspace.'), true)
  assert.equal(seen(r.address()), false)
  r.choose('remote')
  assert.equal(seen(r.address()), true)
  assert.deepEqual([r.token().type, r.token().autocomplete], ['password', 'off'])
})

test('it is not there while health is not ok, or before the first Snapshot', () => {
  const r = setUp()
  r.next({ health: { state: 'blocked', checks: [] } })
  assert.equal(seen(r.element), false)
  r.next({})
  assert.equal(seen(r.element), true)
  r.store.snapshot = null
  r.made.update()
  assert.equal(seen(r.element), false)
})

test('a bad form sends nothing: each error is under its field and linked, and the first gets the focus', () => {
  const r = setUp()
  r.open()
  r.choose('remote')
  r.fill('  ', 'box.example')
  press(r.button('Create'))
  assert.deepEqual(r.calls, [])
  assert.deepEqual(r.errors(), [
    'Give it a name.',
    'Enter an address that starts with https://. http:// works only for this Mac.',
    'Enter the token.'
  ])
  assert.equal(fake.document.activeElement, r.name())
  for (const [field, error] of [[r.name(), 'pk-new-name-error'], [r.address(), 'pk-new-address-error pk-new-address-hint'], [r.token(), 'pk-new-token-error']] as const) {
    assert.equal(field.getAttribute('aria-describedby'), error)
    assert.equal(field.getAttribute('aria-invalid'), 'true')
  }
  r.fill('Bot', 'https://box.example', TOKEN)
  r.choose('docker')
  press(r.button('Create'))
  assert.deepEqual(r.errors(), [])
  assert.equal(r.name().getAttribute('aria-describedby'), null)
})

test('a Docker computer is made standalone, with the name trimmed', () => {
  const r = setUp()
  r.open()
  r.fill('  Bot  ')
  press(r.button('Create'))
  assert.deepEqual(r.calls, [['space.create', { name: 'Bot', workspaceId: null, source: { kind: 'docker' } }]])
})

test('Enter in a field creates, once, and not while an address is still being composed', () => {
  const r = setUp()
  r.open()
  r.fill('Bot')
  r.key('Enter', r.name(), { isComposing: true })
  assert.equal(r.calls.length, 0)
  const event = r.key('Enter', r.name())
  r.key('Enter', r.name(), { repeat: true })
  r.key('Enter', r.name())
  assert.equal(event.defaultPrevented, true)
  assert.equal(r.calls.length, 1)
})

test('the token goes once, and leaves the field in the same tick', () => {
  const r = setUp()
  r.open()
  r.choose('remote')
  r.fill('Box', '  https://box.example  ', TOKEN)
  press(r.button('Create'))
  assert.equal(r.token().value, '')
  assert.deepEqual(r.calls, [
    ['space.create', { name: 'Box', workspaceId: null, source: { kind: 'remote', url: 'https://box.example', token: TOKEN } }]
  ])
  assert.equal(r.element.textContent!.includes(TOKEN), false)
})

test('Create reads Creating… and is off until answered', async () => {
  const r = setUp()
  r.open()
  r.fill('Bot')
  press(r.button('Create'))
  assert.equal(off(r.button('Creating…')), true)
  press(r.button('Creating…'))
  assert.equal(r.calls.length, 1)
  await r.answer(done({ spaceId: 's1' }))
  assert.equal(r.started.join(), 's1')
})

test('made: the form closes and empties, and the focus goes to New computer', async () => {
  const r = setUp()
  r.open()
  r.fill('Bot')
  r.button('Create').focus()
  press(r.button('Create'))
  await r.answer(done({ spaceId: 's1' }))
  assert.equal(seen(r.form()), false)
  assert.equal(fake.document.activeElement, r.button('New computer'))
  r.open()
  assert.equal(r.name().value, '')
  assert.equal(r.address().value, '')
})

test('a name over 60 characters is refused under its field, and nothing is sent', () => {
  const r = setUp()
  r.open()
  // The field takes all that is typed or pasted, so nothing is cut without the person seeing it.
  assert.equal((r.name() as unknown as { maxLength?: number }).maxLength, undefined)
  r.fill('x'.repeat(61))
  press(r.button('Create'))
  assert.deepEqual([r.errors(), r.calls], [['Use at most 60 characters.'], []])
  assert.equal(r.name().getAttribute('aria-describedby'), 'pk-new-name-error')
  assert.equal(fake.document.activeElement, r.name())
  r.fill(`  ${'x'.repeat(60)}  `)
  press(r.button('Create'))
  assert.equal(r.calls[0]![1].name, 'x'.repeat(60))
})

test('the token is sent without the spaces around it', () => {
  const r = setUp()
  r.open()
  r.choose('remote')
  r.fill('Box', 'https://box.example', `  ${TOKEN} `)
  press(r.button('Create'))
  assert.equal(r.calls[0]![1].source.token, TOKEN)
})

test('Escape while text is being composed leaves the form as it is', () => {
  const r = setUp()
  r.open()
  r.fill('Bot')
  const composing = r.key('Escape', r.name(), { isComposing: true })
  assert.deepEqual([seen(r.form()), r.name().value, composing.defaultPrevented], [true, 'Bot', false])
  r.key('Escape', r.name())
  assert.equal(seen(r.form()), false)
})

test('made while pasokon is not ready: New computer is hidden, so the focus is handed on as by Cancel', async () => {
  for (const elsewhere of [false, true]) {
    const r = setUp()
    r.open()
    r.fill('Bot')
    press(r.button('Create'))
    r.next({ health: { state: 'blocked', checks: [] } })
    const other = fake.document.createElement('button')
    fake.document.body.append(other)
    if (elsewhere) other.focus()
    await r.answer(done({ spaceId: 's1' }))
    assert.equal(seen(r.form()), false)
    assert.equal(r.closed(), elsewhere ? 0 : 1, `focus elsewhere: ${elsewhere}`)
  }
})
