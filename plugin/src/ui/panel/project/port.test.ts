// The port under the Project section: what is typed, what is sent and where the focus goes.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { off, press, read, seen } from '../../testing/fake-surface.ts'
import { bot, projectPage, web } from '../../testing/project-page.ts'
import { humanLease, remoteSpace, project } from '../../testing/snapshots.ts'
import { personInput } from '../../view/project/person-request.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const allowed = (port: number | null) => ['project.port', personInput({ spaceId: 'bot', port })]
const manifest = (previewPort: number | null) => ({ kind: 'ok' as const, previewPort, start: true })

async function setUp(...args: Parameters<typeof projectPage> extends [unknown, ...infer Rest] ? Rest : never) {
  const page = await projectPage(fake.document, ...args)
  const part = () => page.section().all((node) => node.className === 'pk-port')[0]!
  const field = () => part().all((node) => node.tagName === 'input')[0]!
  return {
    ...page,
    part,
    field,
    type(text: string) {
      field().focus()
      field().value = text
      field().dispatch('input')
    },
    enter: (init: Record<string, unknown> = {}) => field().dispatch('keydown', { key: 'Enter', ...init }),
    text: () => [...read(part(), 'pk-port-line'), ...read(part(), 'pk-port-error'), ...read(part(), 'pk-port-hint')]
  }
}
const ONE = 'Lets this computer open one port on your Mac. Nothing else on your Mac.'
const HINT = 'Lets this computer open localhost:5173 on your Mac. Nothing else on your Mac.'

test('it is there under the section’s text for a Docker computer, and left out for another', async () => {
  const page = await setUp()
  assert.equal(seen(page.part()), true)
  const parts = page.section().children
  assert.ok(parts.indexOf(page.part()) > parts.findIndex((node: FakeElement) => node.className.includes('pk-project-about')))
  assert.deepEqual([page.field().inputMode, page.field().type], ['numeric', 'text'])
  const label = page.part().all((node) => node.tagName === 'label')[0]!
  assert.deepEqual([label.textContent, label.htmlFor], ['Port on this Mac', page.field().id])
  await page.becomes(remoteSpace('bot', { name: 'Build box', project: project() }))
  assert.equal(seen(page.part()), false)
})

test('the sentence under the field follows what is typed, and typing turns nothing on', async () => {
  const page = await setUp()
  assert.deepEqual(page.text(), [ONE])
  page.type('5173')
  assert.deepEqual([page.text(), page.calls], [[HINT], []])
  page.type('51')
  assert.deepEqual(page.text(), [ONE])
})

test('the field starts with the manifest’s port, and what was typed stays through ten Snapshots', async () => {
  const page = await setUp(bot({ manifest: manifest(5173) }))
  assert.deepEqual([page.field().value, page.text()], ['5173', [HINT]])
  await page.becomes(bot({ manifest: manifest(3000) }))
  assert.equal(page.field().value, '3000')
  page.type('8080')
  for (let i = 0; i < 10; i++) await page.becomes(bot({ manifest: manifest(4000 + i) }))
  assert.equal(page.field().value, '8080')
})

test('another computer starts afresh', async () => {
  const other = { ...bot({ manifest: manifest(3000) }), id: 'web', name: 'web' }
  const page = await setUp()
  await page.next({ spaces: [bot(), other] })
  page.type('8080')
  page.pick('web')
  await page.post('none', null)
  assert.equal(page.field().value, '3000')
  page.pick('bot')
  await page.post('none', null)
  assert.equal(page.field().value, '')
})

test('Allow sends a right number, trimmed', async () => {
  for (const [text, port] of [['1024', 1024], ['49151', 49151], [' 5173 ', 5173]] as const) {
    const page = await setUp()
    page.type(text)
    page.press('Allow')
    assert.deepEqual(page.calls, [allowed(port)], text)
    assert.deepEqual([off(page.button('Allowing…')), page.field().getAttribute('aria-invalid')], [true, null])
    fake.restore()
    fake = useFakeDocument()
  }
})

test('a wrong one sends nothing: the field says why, is invalid and has the focus', async () => {
  for (const text of ['1023', '49152', '5173.5', 'abc', '']) {
    const page = await setUp()
    page.type(text)
    page.press('Allow')
    assert.deepEqual(page.calls, [], text)
    assert.deepEqual(page.text(), ['Enter a number from 1024 to 49151.', ONE])
    assert.equal(page.field().getAttribute('aria-invalid'), 'true')
    assert.equal(page.field().getAttribute('aria-describedby'), 'pk-port-error pk-port-hint')
    assert.ok(fake.document.activeElement === page.field())
    // It says so until the next press, as the New computer form does.
    page.type('5173')
    assert.deepEqual(page.text(), ['Enter a number from 1024 to 49151.', HINT])
    page.press('Allow')
    assert.deepEqual([page.text(), page.field().getAttribute('aria-invalid')], [[HINT], null])
    fake.restore()
    fake = useFakeDocument()
  }
})

test('Enter in the field does what Allow does, once, and not while a character is composed', async () => {
  const page = await setUp()
  page.type('5173')
  page.enter({ isComposing: true })
  page.enter({ repeat: true })
  assert.deepEqual(page.calls, [])
  const event = page.enter()
  page.enter()
  assert.deepEqual([event.defaultPrevented, page.calls], [true, [allowed(5173)]])
})

test('on, there is no field: the port is named and Stop allowing sends null', async () => {
  const page = await setUp(bot({ port: 5173 }))
  assert.equal(seen(page.field()), false)
  assert.deepEqual(page.text(), ['This computer can open localhost:5173 on your Mac.'])
  page.press('Stop allowing')
  assert.deepEqual([page.calls, off(page.button('Stopping…'))], [[allowed(null)], true])
})

test('a refusal stands under the field and is said, until the next press', async () => {
  const page = await setUp()
  page.type('6768')
  page.press('Allow')
  await page.answer(fail('port_blocked', 'That port is in use or not allowed.'))
  const hint = 'Lets this computer open localhost:6768 on your Mac. Nothing else on your Mac.'
  assert.deepEqual(page.text(), ['That port is in use or not allowed.', hint])
  assert.equal(page.said(), 'That port is in use or not allowed.')
  assert.deepEqual([off(page.button('Allow')), page.field().getAttribute('aria-invalid')], [false, null])
  page.press('Allow')
  assert.deepEqual(page.text(), [hint])
})

test('it stays on while the person is in control, and is off when contact is lost or pasokon is not ready', async () => {
  const page = await setUp(bot({}, { lease: humanLease() }))
  assert.equal(off(page.button('Allow')), false)
  await page.next({ health: { state: 'checking', checks: [] } })
  assert.equal(off(page.button('Allow')), true)
  await page.next({ health: { state: 'ok', checks: [] } })
  page.offline(true)
  await page.clock.advance(12_000)
  assert.equal(off(page.button('Allow')), true)
})

test('after Allow the focus is on Stop allowing, and after that on the field', async () => {
  const page = await setUp()
  page.type('5173')
  page.press('Allow')
  await page.accept()
  await page.becomes(bot({ port: 5173 }))
  assert.ok(fake.document.activeElement === page.button('Stop allowing'))
  page.press('Stop allowing')
  await page.accept()
  await page.becomes(bot())
  assert.ok(fake.document.activeElement === page.field())
  assert.equal(page.field().value, '5173')
})

test('a Snapshot that beats the answer moves the focus too', async () => {
  const page = await setUp()
  page.type('5173')
  page.enter()
  await page.becomes(bot({ port: 5173 }))
  assert.ok(fake.document.activeElement === page.button('Stop allowing'))
})

test('it does not fetch the focus from elsewhere', async () => {
  const page = await setUp()
  page.type('5173')
  page.press('Allow')
  const elsewhere = page.button('Sync docs')
  elsewhere.focus()
  await page.becomes(bot({ port: 5173 }))
  assert.ok(fake.document.activeElement === elsewhere)
})

test('a port that changes by itself leaves the focus on the heading, never on what acts', async () => {
  const page = await setUp(bot({ port: 5173 }))
  page.button('Stop allowing').focus()
  await page.becomes(bot())
  assert.ok(fake.document.activeElement === page.heading())
  page.field().focus()
  await page.becomes(bot({ port: 5173 }))
  assert.ok(fake.document.activeElement === page.heading())
})

test('a press that began on another computer sends nothing', async () => {
  const other = { ...bot({ port: 5173 }), id: 'web', name: 'web' }
  const page = await setUp(bot({ port: 5173 }))
  await page.next({ spaces: [bot({ port: 5173 }), other] })
  const button = page.button('Stop allowing')
  button.dispatch('pointerdown')
  page.pick('web')
  await page.post('none', null)
  button.dispatch('click', { detail: 1 })
  assert.deepEqual(page.calls, [])
})

test('nothing of the port is on show where the section is not', async () => {
  const page = await setUp()
  await page.becomes(bot({}, { status: { kind: 'stopped' } }))
  assert.equal(seen(page.part()), false)
  await page.next({ spaces: [web] })
})
