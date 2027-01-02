// Where the sidebar's focus is once another computer is on show: never on a control of the old one.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Space } from '../../protocol.ts'
import { useFakeDocument, type FakeElement } from '../testing/fake-dom.ts'
import { press, withClass } from '../testing/fake-surface.ts'
import { panelPage } from '../testing/panel-page.ts'
import { agentLease, askingLease, remoteSpace, snapshot, space } from '../testing/snapshots.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

type Page = Awaited<ReturnType<typeof panelPage>>

const APP = { id: 'ws-app', name: 'app', local: true }
const DOCS = { id: 'ws-docs', name: 'docs', local: true }
const app = space('app', { workspace: { id: 'ws-app', name: 'app' } })
const docs = space('docs', { workspace: { id: 'ws-docs', name: 'docs' } })

const on = (spaces: Space[] = [app, docs]) => panelPage(fake.document, snapshot(1, { spaces, focused: APP }))
const focus = () => fake.document.activeElement
const heading = (page: Page) => page.body.all((node) => node.className.includes('pk-heading'))[0]!

const AT: Record<string, (page: Page) => FakeElement> = {
  'Take Control': (page) => page.button('Take Control'),
  'the picture': (page) => page.body.all((node) => node.className === 'pk-canvas')[0]!,
  More: (page) => page.button('More'),
  'Open Full Tab': (page) => page.button('Open Full Tab')
}

for (const [what, find] of Object.entries(AT)) {
  test(`a focus on ${what} goes to the new computer's name as the workspace changes`, async () => {
    const page = await on()
    find(page).focus()
    await page.next({ focused: DOCS })
    assert.equal(page.shown(), 'docs')
    assert.ok(focus() === heading(page))
  })
}

test('a focus on Hand Back goes to the name as its computer is deleted', async () => {
  const asks = { lease: askingLease() }
  const page = await on([{ ...app, ...asks }, { ...docs, ...asks }])
  page.button('Hand Back').focus()
  await page.next({ spaces: [{ ...docs, ...asks }] })
  assert.ok(focus() === heading(page))
})

for (const [what, open] of [
  ['an open More menu', (page: Page) => press(page.button('More'))],
  ['a question More asked', (page: Page) => (press(page.button('More')), press(page.button('Reset…')))]
] as const) {
  test(`${what} closes with the computer, and the focus goes to the name`, async () => {
    const page = await on()
    open(page)
    await page.next({ focused: DOCS })
    assert.ok(focus() === heading(page))
  })
}

test('logs that close with their computer leave the focus on the list’s heading, not on More', async () => {
  const page = await on()
  press(page.button('More'))
  press(page.button('Logs'))
  await page.next({ spaces: [docs], focused: DOCS })
  assert.ok(focus() === withClass(page.part('pk-computers'), 'pk-part-heading')[0])
})

test('with no computer to show, the focus goes where the panel puts it then', async () => {
  const stopped = space('web', { workspace: null, status: { kind: 'stopped' } })
  const page = await on([app, stopped])
  page.button('More').focus()
  await page.next({ spaces: [stopped] })
  assert.ok(focus() === withClass(page.part('pk-computers'), 'pk-part-heading')[0])
})

test('picking a computer in the list keeps the focus in the list', async () => {
  const page = await on()
  page.pick('docs')
  await page.next({})
  assert.equal(page.shown(), 'docs')
  assert.equal(focus()!.getAttribute('data-id'), 'docs')
})

test('Show on the row that needs you still leads to the name', async () => {
  const page = await on([app, { ...docs, lease: askingLease() }])
  press(page.button('Show', page.part('pk-needs')))
  assert.ok(focus() === heading(page))
})

for (const [what, open] of [
  ['New computer', (page: Page) => (press(page.button('New computer')), page.field('pk-new-name'))],
  ['the logs', (page: Page) => (press(page.button('More')), press(page.button('Logs')), page.button('Refresh'))]
] as const) {
  test(`what is being done in ${what} is not touched by a change of computer`, async () => {
    const page = await on()
    const field = open(page)
    field.focus()
    await page.next({ focused: DOCS })
    assert.equal(page.shown(), 'docs')
    assert.ok(focus() === field)
  })
}

test('another Snapshot of the same computer moves nothing', async () => {
  const page = await on()
  const take = page.button('Take Control')
  take.focus()
  await page.next({ spaces: [{ ...app, lease: agentLease(2) }, docs] })
  assert.ok(focus() === take)
})

for (const [what, ask, change] of [
  ['More’s Reset question', (page: Page) => (press(page.button('More')), press(page.button('Reset…'))), { can: { ...app.can, reset: false } }],
  ['the picture’s Stop question', (page: Page) => press(page.button('Stop', page.part('pk-screen'))), { status: { kind: 'running' } as const }]
] as const) {
  test(`${what}, withdrawn by itself, leaves the focus on the computer’s name`, async () => {
    const paused = { ...app, status: { kind: 'suspended', why: 'person' } as const }
    const page = await on([paused, docs])
    ask(page)
    await page.next({ spaces: [{ ...paused, ...change }, docs] })
    assert.ok(focus() === heading(page))
  })
}

test('the question about a removed workspace’s computer, withdrawn, leaves the focus on the list’s heading', async () => {
  const gone = space('old', { name: 'old-feature', workspace: null, removedWorkspace: 'old-feature' })
  const page = await on([app, gone])
  press(page.button('Delete…', page.part('pk-removed')))
  await page.next({ spaces: [app, { ...gone, removedWorkspace: null }] })
  assert.ok(focus() === withClass(page.part('pk-computers'), 'pk-part-heading')[0])
})

test('a focus on More goes to the name as the workspace changes to a remote computer', async () => {
  const far = remoteSpace('far', { workspace: { id: 'ws-docs', name: 'docs' } })
  const page = await on([app, far])
  page.button('More').focus()
  await page.next({ focused: DOCS })
  assert.equal(page.shown(), 'far')
  assert.ok(focus() === heading(page))
  press(page.button('More'))
  assert.ok(page.button('Remove…'))
  assert.equal(page.calls.filter(([name]) => name === 'external.prepare').length, 0)
})
