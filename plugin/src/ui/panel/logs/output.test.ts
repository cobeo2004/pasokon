// The same view with a computer's project output in it: its words, its file and starting afresh.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { done } from '../../core/result.ts'
import { settle } from '../../testing/fake-clock.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, off, press, read, seen, withClass } from '../../testing/fake-surface.ts'
import { bot, projectPage } from '../../testing/project-page.ts'
import { snapshot, space } from '../../testing/snapshots.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { createLogs } from './logs.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const lines = (...text: string[]) => done({ lines: text, truncated: false })

function setUp() {
  const host = fakeSurface(fake.document, snapshot(1, { spaces: [space('app', { name: 'my/app' })] }))
  const saves: { suggestedName: string; data: string }[] = []
  let failSave: (error: Error) => void
  const surface = Object.assign(host.surface as object, {
    saveFile: (options: (typeof saves)[number]) => {
      saves.push(options)
      return new Promise((_, reject) => (failSave = reject))
    }
  }) as unknown as Surface
  const said: string[] = []
  const logs = createLogs(surface, { say: (text) => void said.push(text), onToggle: () => {}, onClosed: () => {} })
  const element = logs.element as unknown as FakeElement
  fake.document.body.append(element)
  const box = () => element.all((node) => node.tagName === 'pre')[0]!
  return {
    ...host,
    logs,
    element,
    saves,
    said,
    text: () => box().textContent,
    heading: () => withClass(element, 'pk-part-heading')[0]!,
    button: (label: string) => buttons(element, label)[0]!,
    note: () => read(element, 'pk-logs-note'),
    async saveFails() {
      failSave(new Error('no'))
      await settle()
    }
  }
}

test('the output is asked of the project, under its own title, as plain text', async () => {
  const r = setUp()
  r.logs.open('app', 'output')
  assert.deepEqual(r.calls, [['project.output', { spaceId: 'app' }]])
  assert.equal(r.heading().textContent, 'Output on my/app')
  assert.ok(fake.document.activeElement === r.heading())
  await r.answer(lines('one', '<b>two</b>'))
  assert.equal(r.text(), 'one\n<b>two</b>')
  press(r.button('Refresh'))
  assert.equal(r.calls.at(-1)![0], 'project.output')
})

test('with none yet it says so, and there is nothing to save', async () => {
  const r = setUp()
  r.logs.open('app', 'output')
  await r.answer(lines('', ' '))
  assert.equal(r.element.textContent!.includes('No output yet.'), true)
  assert.equal(off(r.button('Save…')), true)
})

test('it saves as the computer’s output, and a save that fails says so', async () => {
  const r = setUp()
  r.logs.open('app', 'output')
  await r.answer(lines('one'))
  press(r.button('Save…'))
  assert.deepEqual([r.saves[0]!.suggestedName, r.saves[0]!.data], ['my-app-output.txt', 'one\n'])
  await r.saveFails()
  assert.deepEqual([r.note(), r.said], [["Couldn't save the output."], ["Couldn't save the output."]])
})

test('changing between logs and output starts afresh, and a late answer for the other is dropped', async () => {
  const r = setUp()
  r.logs.open('app')
  r.logs.open('app', 'output')
  assert.deepEqual(r.calls.map(([name]) => name), ['space.logs', 'project.output'])
  await r.answer(lines('a log line'))
  assert.equal(r.text(), '')
  await r.answer(lines('an output line'))
  assert.equal(r.text(), 'an output line')
  r.logs.open('app', 'output')
  assert.deepEqual([r.calls.length, r.text()], [3, ''], 'another run may have failed since, so it is asked again')
  await r.answer(lines('of the later run'))
  assert.equal(r.text(), 'of the later run')
  r.logs.open('app')
  assert.deepEqual([r.heading().textContent, r.text()], ['Logs for my/app', ''])
  assert.equal(r.element.textContent!.includes('of the later run'), false)
})

test('Close leaves no line of it in the page', async () => {
  const r = setUp()
  r.logs.open('app', 'output')
  await r.answer(lines('private'))
  press(r.button('Close'))
  assert.equal(seen(r.element), false)
  assert.equal(fake.document.body.textContent!.includes('private'), false)
})

test('Show output opens it for the shown computer, and Close gives the focus back to it', async () => {
  const failure = { code: 'setup_failed' as const, message: 'The project setup failed.', details: [], output: true }
  const page = await projectPage(fake.document, bot({ failure }))
  page.press('Show output')
  assert.deepEqual(page.calls, [['project.output', { spaceId: 'bot' }]])
  await page.answer(lines('npm ERR'))
  const logs = page.part('pk-logs')
  assert.equal(page.part('pk-logs-box').textContent, 'npm ERR')
  assert.equal(page.body.all((node) => node.id === 'pk-logs-title')[0]!.textContent, 'Output on Build box')
  press(buttons(logs, 'Close')[0]!)
  assert.ok(fake.document.activeElement === page.button('Show output'))
})
