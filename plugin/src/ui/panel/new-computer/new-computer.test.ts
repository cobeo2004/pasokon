import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Failure, Snapshot } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, off, press, read, seen, withClass } from '../../testing/fake-surface.ts'
import { snapshot } from '../../testing/snapshots.ts'
import { createNewComputer } from './new-computer.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const TOKEN = 'sk-secret-123'

function setUp({ takes = false } = {}) {
  const host = fakeSurface(fake.document)
  const started: string[] = []
  const refusals: Failure[] = []
  const said: string[] = []
  const made = createNewComputer(host.surface, {
    onStarted: (id) => void started.push(id),
    onRefused: (error) => (refusals.push(error), takes),
    say: (text) => void said.push(text)
  })
  const element = made.element as unknown as FakeElement
  fake.document.body.append(element)
  made.update()
  const find = (id: string) => element.all((node) => node.id === id)[0]!
  const r = {
    ...host,
    made,
    element,
    started,
    refusals,
    said,
    button: (label: string) => buttons(element, label)[0]!,
    name: () => find('pk-new-name'),
    address: () => find('pk-new-address'),
    token: () => find('pk-new-token'),
    form: () => element.all((node) => node.tagName === 'form')[0]!,
    open() {
      press(r.button('New computer'))
    },
    choose(where: 'docker' | 'remote') {
      for (const id of ['docker', 'remote']) find(`pk-where-${id}`).checked = id === where
      find(`pk-where-${where}`).dispatch('change')
    },
    fill(name: string, address = '', token = '') {
      r.name().value = name
      r.address().value = address
      r.token().value = token
    },
    key(key: string, on: FakeElement, init: Record<string, unknown> = {}) {
      on.focus()
      return on.dispatch('keydown', { key, ...init })
    },
    errors: () => read(element, 'pk-field-error'),
    refusal: () => read(element, 'pk-refused'),
    next(over: Partial<Snapshot>) {
      host.store.snapshot = snapshot(2, over)
      made.update()
    },
    lose() {
      host.store.lost = true
      made.update()
    }
  }
  return r
}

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
  for (const [field, error] of [[r.name(), 'pk-new-name-error'], [r.address(), 'pk-new-address-error'], [r.token(), 'pk-new-token-error']] as const) {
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
  assert.deepEqual(r.said, ['That address did not answer. Enter the token again.'])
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
