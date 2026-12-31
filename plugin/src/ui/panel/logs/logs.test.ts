import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Space } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, off, press, read, seen, withClass } from '../../testing/fake-surface.ts'
import { settle } from '../../testing/fake-clock.ts'
import { snapshot, space } from '../../testing/snapshots.ts'
import { createLogs } from './logs.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

type Save = { suggestedName: string; mimeType: string; data: string }

function setUp(spaces: Space[] = [space('app'), space('bot')]) {
  const host = fakeSurface(fake.document, snapshot(1, { spaces }))
  const saves: Save[] = []
  let saving: { resolve: (value: unknown) => void; reject: (error: Error) => void }
  const surface = Object.assign(host.surface as object, {
    saveFile: (options: Save) => {
      saves.push(options)
      return new Promise((resolve, reject) => (saving = { resolve, reject }))
    }
  }) as unknown as Surface
  const said: string[] = []
  let elsewhere = 0
  let toggled = 0
  const logs = createLogs(surface, {
    say: (text) => void said.push(text),
    onToggle: () => {
      toggled++
      logs.update()
    },
    onClosed: () => void elsewhere++
  })
  const element = logs.element as unknown as FakeElement
  const more = fake.document.createElement('button')
  fake.document.body.append(more, element)
  logs.update()
  const box = () => element.all((node) => node.tagName === 'pre')[0]!
  return {
    ...host,
    logs,
    element,
    more,
    saves,
    said,
    box,
    text: () => box().textContent,
    elsewhere: () => elsewhere,
    toggled: () => toggled,
    button: (label: string) => buttons(element, label)[0]!,
    note: () => read(element, 'pk-logs-note'),
    heading: () => withClass(element, 'pk-part-heading')[0]!,
    async saved(value: unknown) {
      if (value instanceof Error) saving.reject(value)
      else saving.resolve(value)
      await settle()
    },
    open(id = 'app') {
      more.focus()
      logs.open(id)
    },
    next(spaces: Space[]) {
      host.store.snapshot = snapshot(2, { spaces })
      logs.update()
    }
  }
}

const lines = (...text: string[]) => done({ lines: text, truncated: false })

test('opening asks for the lines once, takes the place, and puts the focus on the heading', async () => {
  const r = setUp()
  assert.equal(seen(r.element), false)
  r.open()
  assert.equal(seen(r.element), true)
  assert.equal(r.logs.showing, true)
  assert.equal(r.heading().textContent, 'Logs for app')
  assert.equal(fake.document.activeElement, r.heading())
  assert.deepEqual(r.calls, [['space.logs', { spaceId: 'app' }]])
  await r.answer(lines('one', '<b>two</b>'))
  assert.equal(r.text(), 'one\n<b>two</b>')
  assert.equal(r.box().tabIndex, 0)
  assert.equal(r.box().getAttribute('aria-labelledby'), r.heading().id)
})

test('pressing Logs again for the same computer asks for nothing more', () => {
  const r = setUp()
  r.open()
  r.more.focus()
  r.logs.open('app')
  assert.equal(r.calls.length, 1)
  assert.equal(fake.document.activeElement, r.heading())
})

test('Refresh asks again and keeps the old lines until the new ones are in', async () => {
  const r = setUp()
  r.open()
  await r.answer(lines('old'))
  press(r.button('Refresh'))
  assert.deepEqual([r.calls.length, r.text()], [2, 'old'])
  await r.answer(lines('new'))
  assert.equal(r.text(), 'new')
  press(r.button('Refresh'))
  await r.answer(fail('space_not_running', 'It is not running.'))
  assert.deepEqual([r.text(), read(r.element, 'pk-refused'), r.said], ['new', ['It is not running.'], ['It is not running.']])
})

test('a late answer to an earlier request, or for another computer, is dropped', async () => {
  const r = setUp()
  r.open()
  press(r.button('Refresh'))
  r.logs.open('bot')
  assert.equal(r.text(), '')
  // The two asked about app come in first.
  await r.answer(lines('app, first'))
  await r.answer(lines('app, second'))
  assert.equal(r.text(), '')
  await r.answer(lines('bot'))
  assert.equal(r.text(), 'bot')
  press(r.button('Refresh'))
  press(r.button('Refresh'))
  await r.answer(lines('older'))
  assert.equal(r.text(), 'bot')
  await r.answer(lines('newer'))
  assert.equal(r.text(), 'newer')
})

test('it goes to the end only when it was at the end, or had nothing yet', async () => {
  const r = setUp()
  r.open()
  const box = r.box()
  Object.assign(box, { scrollHeight: 500, scrollTop: 0, clientHeight: 100 })
  await r.answer(lines('one'))
  assert.equal(box.scrollTop, 500, 'the first lines')
  box.scrollTop = 40
  press(r.button('Refresh'))
  await r.answer(lines('one', 'two'))
  assert.equal(box.scrollTop, 40, 'read further up, it stays put')
  box.scrollTop = 400
  press(r.button('Refresh'))
  Object.assign(box, { scrollHeight: 500 })
  await r.answer(lines('one', 'two', 'three'))
  assert.equal(box.scrollTop, 500)
})

test('Save… hands the lines to Orca in the press, and says how it went', async () => {
  const r = setUp([space('app', { name: 'my/app' })])
  r.open()
  await r.answer(lines('one', 'two'))
  press(r.button('Save…'))
  assert.deepEqual(r.saves, [{ suggestedName: 'my-app-logs.txt', mimeType: 'text/plain', data: 'one\ntwo\n' }])
  await r.saved({ status: 'saved' })
  assert.deepEqual([r.note(), r.said], [['Saved'], ['Saved']])
  await r.clock.advance(4000)
  assert.deepEqual(r.note(), [])
  press(r.button('Save…'))
  await r.saved({ status: 'cancelled' })
  assert.deepEqual(r.note(), [])
  press(r.button('Save…'))
  await r.saved(new Error('not_supported'))
  assert.deepEqual([r.note(), r.said.at(-1)], [["Couldn't save the logs."], "Couldn't save the logs."])
})

test('Close drops the lines and gives the focus back to what opened it', async () => {
  const r = setUp()
  r.open()
  await r.answer(lines('private'))
  press(r.button('Close'))
  assert.deepEqual([seen(r.element), r.logs.showing, r.text()], [false, false, ''])
  assert.equal(fake.document.activeElement, r.more)
  assert.equal(r.element.textContent!.includes('private'), false)
})

test('with what opened it gone, or the picture, the focus goes where it is told', () => {
  for (const spoil of [{ hidden: true }, { tagName: 'canvas' }]) {
    const r = setUp()
    r.open()
    Object.assign(r.more, spoil)
    press(r.button('Close'))
    assert.equal(r.elsewhere(), 1)
  }
})

test('it closes when its computer goes, and leaves the focus alone if it was elsewhere', async () => {
  const r = setUp()
  r.open()
  await r.answer(lines('x'))
  r.next([space('bot')])
  assert.deepEqual([seen(r.element), r.text()], [false, ''])
  assert.equal(fake.document.activeElement, r.more)
  const away = setUp()
  away.open()
  const other = fake.document.createElement('button')
  fake.document.body.append(other)
  other.focus()
  away.next([space('bot')])
  assert.equal(fake.document.activeElement, other)
})

test('without contact it does not open, and every button is off', async () => {
  const r = setUp()
  r.store.lost = true
  r.open()
  assert.deepEqual([r.calls.length, seen(r.element)], [0, false])
  r.store.lost = false
  r.open()
  await r.answer(lines('x'))
  r.store.lost = true
  r.logs.update()
  for (const label of ['Refresh', 'Save…', 'Close']) {
    assert.equal(off(r.button(label)), true, label)
    press(r.button(label))
  }
  assert.deepEqual([r.calls.length, r.saves.length, seen(r.element)], [1, 0, true])
})

test('a first request that is refused leaves no empty box', async () => {
  const r = setUp()
  r.open()
  await r.answer(fail('backend_failed', 'No logs.'))
  assert.deepEqual([seen(r.box()), read(r.element, 'pk-refused')], [false, ['No logs.']])
})

test('an answer for a computer whose logs are no longer open is neither shown nor said', async () => {
  const r = setUp()
  r.open()
  press(r.button('Close'))
  await r.answer(fail('backend_failed', 'Too late.'))
  assert.deepEqual(r.said, [])
  r.open()
  r.logs.open('bot')
  await r.answer(fail('backend_failed', 'About app.'))
  assert.deepEqual([r.said, read(r.element, 'pk-refused')], [[], []])
})

test('a log of blank lines shows no box', async () => {
  const r = setUp()
  r.open()
  await r.answer(lines('', '  '))
  assert.deepEqual([seen(r.box()), off(r.button('Save…'))], [false, true])
  assert.equal(r.element.textContent!.includes('No logs yet.'), true)
})
