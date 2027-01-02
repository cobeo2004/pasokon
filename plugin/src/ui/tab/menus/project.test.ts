// The tab's Project menu: the section's actions as items, and the question beside More's.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Project, Snapshot, Space } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { press } from '../../testing/fake-surface.ts'
import { humanLease, project, snapshot, space } from '../../testing/snapshots.ts'
import { naming, tabPage } from '../../testing/tab-page.ts'
import { personInput } from '../../view/project/person-request.ts'
import type { Surface } from '../../view/surface/surface.ts'
import { createProjectMenu } from './project.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const DOCS = { id: 'ws-docs', name: 'docs' }
const APP = { id: 'ws-app', name: 'app' }
const synced = (workspace = DOCS) => ({ workspace, at: Date.now(), files: 2, bytes: 10 })
const OK = { kind: 'ok' as const, previewPort: null, start: true }
const server = { state: 'running' as const, url: 'http://localhost:5173' }
const job = { step: 'copying' as const, by: 'person' as const, startedAt: 1, done: 1, total: 2 }
const failure = (output: boolean) => ({ code: 'setup_failed' as const, message: '<b>Broke.</b>', details: ['a'], output })

const box = (over: Partial<Project> | null, extra: Partial<Space> = {}) =>
  space('app', { name: 'Build box', project: over && project(over), ...extra })
const ran = (op: string, workspaceId: string | null = null) => ['project.run', personInput({ spaceId: 'app', op, workspaceId })]

async function setUp(first: Space = box({}), over: Partial<Snapshot> = {}) {
  const page = await tabPage(fake.document, snapshot(1, { spaces: [first, space('web')], focused: { ...DOCS, local: true }, ...over }))
  const menuOf = (label: string) =>
    page.body.all((node) => node.className === 'pk-menu' && node.children[0]!.textContent === label)[0]!
  const menu = () => menuOf('Project')
  const button = () => menu().children[0]!
  const rows = () => menu().children[1]!.children
  const questions = () => page.part('pk-tab-question')?.all((node) => node.className === 'pk-confirm') ?? []
  const asked = () =>
    page.body
      .all((node) => node.className === 'pk-confirm' && node.parent!.className === 'pk-tab-question' && !node.hidden)
      .map((node) => node.children[0]!.textContent)
  return {
    ...page,
    menuOf,
    menu,
    questions,
    asked,
    /** The items as `label`, or `label / line under it`, with `(…)` around one that is off. */
    items: () =>
      rows().map((row) => {
        const [label, note] = row.children as [FakeElement, FakeElement]
        const text = note.textContent ? `${label.textContent} / ${note.textContent}` : label.textContent
        return row.getAttribute('aria-disabled') === 'true' ? `(${text})` : text
      }),
    row: (label: string) => rows().find((row) => row.children[0]!.textContent === label)!,
    choose(label: string) {
      if (menu().children[1]!.hidden) press(button())
      press(rows().find((row) => row.children[0]!.textContent === label)!)
    },
    becomes: (next: Space) => page.next({ spaces: [next, space('web')] }),
    said: () => page.part('pk-tab-message')?.textContent ?? ''
  }
}

test('Project stands before Clipboard, and only for a computer with a project', async () => {
  const page = await setUp()
  const labels = page.part('pk-tab-menus').children.filter((menu) => !menu.hidden).map((menu) => menu.children[0]!.textContent)
  assert.deepEqual(labels.slice(0, 2), ['Project', 'Clipboard'])
  await page.becomes(box(null))
  assert.equal(page.menu().hidden, true)
})

test('Sync carries line 1, Stop server the server’s line', async () => {
  const page = await setUp(box({ synced: synced(), manifest: OK, ready: true, server }))
  assert.match(page.items()[0]!, /^Sync docs again \/ Synced docs at .*, 2 files$/)
  assert.deepEqual(page.items().slice(1), ['Run setup again', 'Stop server / Server ready at http://localhost:5173'])
})

test('while a job runs the only item is Cancel, with what happens now under it', async () => {
  const page = await setUp(box({ job }))
  assert.deepEqual(page.items(), ['Cancel / Copying 1 of 2 files…'])
  page.choose('Cancel')
  assert.deepEqual(page.calls, [ran('cancel')])
})

test('an item that is off says why in its line’s place, and Stop server stays while the person has control', async () => {
  const page = await setUp(box({ synced: synced(), manifest: OK, server }, { lease: humanLease() }))
  assert.deepEqual(page.items(), [
    '(Sync docs again / Hand back first)',
    '(Run setup / Hand back first)',
    'Stop server / Server ready at http://localhost:5173'
  ])
  await page.becomes(box({}, { status: { kind: 'stopped' } }))
  assert.deepEqual(page.items(), ['(Sync docs / Start this computer first)'])
  await page.next({ health: { state: 'checking', checks: [] } })
  assert.deepEqual(page.items(), ["(Sync docs / pasokon isn't ready)"])
})

test('while a request is on its way each item keeps its label and says Working…', async () => {
  const page = await setUp(box({ synced: synced(), manifest: OK, server }))
  page.choose('Sync docs again')
  assert.deepEqual(page.items(), [
    '(Sync docs again / Working…)',
    '(Run setup / Working…)',
    '(Stop server / Working…)'
  ])
  await page.answer(done(null))
  await page.becomes(box({ synced: synced(), manifest: OK, server }))
  assert.match(page.items()[0]!, /^Sync docs again \/ Synced/)
})

test('a mistake keeps Run setup in its place, off, and says so; the details stay in the sidebar', async () => {
  const page = await setUp(box({ synced: synced(), manifest: { kind: 'invalid', details: ['preview.port'] } }))
  assert.equal(page.items()[1], '(Run setup / .pasokon.json has a mistake)')
  assert.equal(page.body.textContent!.includes('preview.port'), false)
})

test('a failure adds Dismiss with its message as text, and where the output is', async () => {
  const page = await setUp(box({ failure: failure(true) }))
  assert.equal(page.items().at(-1), 'Dismiss: <b>Broke.</b> / Open pasokon in the sidebar to see the output.')
  assert.equal(page.menu().all((node) => node.tagName === 'b').length, 0)
  page.choose('Dismiss: <b>Broke.</b>')
  assert.deepEqual(page.calls, [ran('dismiss')])
  await page.answer(done(null))
  await page.becomes(box({ failure: failure(false) }))
  assert.equal(page.items().at(-1), 'Dismiss: <b>Broke.</b>')
})

test('a sync sends the workspace it showed, and one for another workspace is another item', async () => {
  const page = await setUp()
  press(page.menu().children[0]!)
  const docs = page.row('Sync docs')
  await page.next({ focused: { ...APP, local: true } })
  // A browser clicks nothing once what was pressed has left the page.
  assert.deepEqual([docs.isConnected, page.row('Sync app') === docs], [false, false])
  page.choose('Sync app')
  assert.deepEqual(page.calls, [ran('sync', 'ws-app')])
})

test('a refusal, a new failure and a finished job are said on the message line', async () => {
  const page = await setUp()
  page.choose('Sync docs')
  await page.answer(fail('space_busy', 'Something else is already running on this computer.'))
  assert.equal(page.said(), 'Something else is already running on this computer.')
  await page.becomes(box({ job: { ...job, step: 'setup' } }))
  assert.equal(page.said(), 'Something else is already running on this computer.')
  await page.becomes(box({ ready: true }))
  assert.equal(page.said(), 'Setup finished')
  await page.becomes(box({ failure: failure(false) }))
  assert.equal(page.said(), '<b>Broke.</b>')
  await page.clock.advance(4000)
  assert.equal(page.said(), '')
})

test('nothing is said of a computer the file no longer names', async () => {
  const page = await setUp()
  page.choose('Sync docs')
  await page.file(naming('web'))
  await page.answer(fail('space_busy', 'Too late.'))
  assert.equal(page.said(), '')
})

test('another workspace is asked about in the layer over the picture, starting on Cancel', async () => {
  const page = await setUp(box({ synced: synced(APP) }))
  page.choose('Sync docs')
  assert.deepEqual(page.asked(), ['Replace app with docs on Build box? Everything in /workspace there is removed.'])
  assert.deepEqual([fake.document.activeElement!.textContent, page.calls], ['Cancel', []])
  press(page.button('Replace'))
  assert.deepEqual([page.asked(), page.calls], [[], [ran('sync', 'ws-docs')]])
  assert.ok(fake.document.activeElement === page.menu().children[0])
})

test('asking in one menu withdraws the other’s question, and the focus lands on the new one’s Cancel', async () => {
  const page = await setUp(box({ synced: synced(APP) }))
  const more = () => {
    press(page.button('More'))
    press(page.button('Reset…'))
  }
  more()
  page.choose('Sync docs')
  assert.deepEqual(page.asked().length, 1)
  assert.match(page.asked()[0]!, /^Replace app with docs/)
  const cancel = () => fake.document.activeElement!
  assert.equal(cancel().textContent, 'Cancel')
  assert.ok(page.questions()[1]!.contains(cancel()))
  more()
  assert.deepEqual(page.asked().length, 1)
  assert.equal(page.asked()[0]!.startsWith('Replace'), false)
  assert.ok(page.questions()[0]!.contains(cancel()))
  assert.equal(cancel().textContent, 'Cancel')
})

test('a question that no longer fits is withdrawn, and leaves the focus on the name', async () => {
  const page = await setUp(box({ synced: synced(APP) }))
  page.choose('Sync docs')
  await page.next({ focused: { id: 'ws-www', name: 'www', local: true } })
  assert.deepEqual([page.asked(), page.calls], [[], []])
  assert.ok(fake.document.activeElement === page.name())
})

test('after a press the focus goes back to the picture while the person has control', () => {
  let focused = 0
  const calls: unknown[] = []
  const surface = {
    document: fake.document,
    controlling: true,
    ready: true,
    settling: false,
    locale: 'en-GB',
    store: { lost: false, snapshot: snapshot(1) },
    canvas: { focus: () => void focused++ },
    request: (...call: unknown[]) => (calls.push(call), new Promise(() => {}))
  }
  const made = createProjectMenu(surface as unknown as Surface, {
    rest() {},
    onAsk() {},
    starting() {},
    changed() {},
    tell() {}
  })
  made.items(box({ server }, { lease: humanLease() })).find((item) => item.label === 'Stop server')!.run()
  assert.deepEqual([focused, calls.length], [1, 1])
})

test('with the file on another computer, no focus stays on the menu or its question', async () => {
  for (const found of [synced(), synced(APP)]) {
    const page = await setUp(box({ synced: found }))
    press(page.menu().children[0]!)
    if (found.workspace === APP) page.choose('Sync docs')
    await page.file(naming('web'))
    assert.ok(fake.document.activeElement === page.name())
    assert.deepEqual([page.asked(), page.menu().hidden], [[], true])
    fake.restore()
    fake = useFakeDocument()
  }
})

