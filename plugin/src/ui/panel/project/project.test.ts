// The Project section: what it shows and when, and what a press sends.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Project } from '../../../protocol.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { off, press, seen } from '../../testing/fake-surface.ts'
import { APP, bot, job, projectPage, ran, synced, web } from '../../testing/project-page.ts'
import { humanLease, space } from '../../testing/snapshots.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const OK = { kind: 'ok' as const, previewPort: null, start: true }
const ABOUT = 'Replaces the copied files in /workspace, also ones changed on this computer. Secret files such as .env are left out.'

test('it stands between the shown computer and the list, under the heading Project', async () => {
  const page = await projectPage(fake.document)
  const parts = page.body.children[0]!.children
  const at = parts.indexOf(page.section())
  assert.ok(seen(page.section()))
  assert.ok(at > parts.findIndex((part) => part.all((node) => node.className === 'pk-shown').length > 0))
  assert.ok(at < parts.findIndex((part) => part.className.includes('pk-computers')))
  assert.deepEqual([page.heading().textContent, page.heading().tabIndex], ['Project', -1])
})

test('from the top: line 1, line 2, the buttons, the reason and what a sync does', async () => {
  const held = bot({ synced: synced(), job: null, server: { state: 'running', url: 'http://localhost:5173' } }, { lease: humanLease() })
  const page = await projectPage(fake.document, held)
  const text = page.section().textContent
  const order = ['Synced docs at', 'Server ready at http://localhost:5173', 'Sync docs again', 'Stop server', 'Hand back first', ABOUT]
  const places = order.map((words) => text.indexOf(words))
  assert.ok(places.every((place, i) => place > (places[i - 1] ?? -1)), places.join())
})

test('it is not on show without a project, on a computer that is not running, or where Setup stands', async () => {
  const page = await projectPage(fake.document)
  await page.becomes(bot({}, { project: null }))
  assert.equal(seen(page.section()), false)
  await page.becomes(bot({}, { status: { kind: 'suspended', why: 'person' } }))
  assert.equal(seen(page.section()), false)
  await page.becomes(bot())
  assert.equal(seen(page.section()), true)
  await page.next({ health: { state: 'blocked', checks: [] } })
  await page.clock.advance(3000)
  assert.equal(seen(page.section()), false)
})

test('Sync sends the workspace it showed, once, however often it is pressed', async () => {
  const page = await projectPage(fake.document)
  page.press('Sync docs')
  assert.deepEqual([page.labels(), off(page.button('Syncing…'))], [['Syncing…'], true])
  page.press('Syncing…')
  assert.deepEqual(page.calls, [ran('sync', 'ws-docs')])
  assert.deepEqual(page.keyed, ['project.run'], 'with the page’s key')
})

test('each button sends its op with its workspace', async () => {
  const cases: [Partial<Project>, string, unknown][] = [
    [{ synced: synced({ workspace: APP }), manifest: OK }, 'Run setup', ran('setup', 'ws-app')],
    [{ synced: synced(), manifest: OK, ready: true }, 'Start server', ran('start')],
    [{ server: { state: 'running', url: null } }, 'Stop server', ran('stop')],
    [{ job: job('setup') }, 'Cancel', ran('cancel')],
    [{ failure: { code: 'sync_failed', message: 'No.', details: [], output: false } }, 'Dismiss', ran('dismiss')]
  ]
  for (const [over, label, sent] of cases) {
    const page = await projectPage(fake.document, bot(over))
    page.press(label)
    assert.deepEqual(page.calls, [sent], label)
    fake.restore()
    fake = useFakeDocument()
  }
})

test('a request is over with a refusal: its sentence stands under the buttons and is said once', async () => {
  const page = await projectPage(fake.document)
  page.press('Sync docs')
  await page.refuse('Something else is running.')
  assert.deepEqual([page.refused(), page.said(), page.labels()], ['Something else is running.', 'Something else is running.', ['Sync docs']])
  assert.equal(off(page.button('Sync docs')), false)
  page.part('pk-news').textContent = ''
  await page.next({})
  assert.deepEqual([page.refused(), page.said()], ['Something else is running.', ''])
  page.press('Sync docs')
  assert.equal(page.refused(), '')
})

test('a press that only asks takes an old refusal away too', async () => {
  const page = await projectPage(fake.document, elsewhere())
  page.press('Sync docs')
  await page.later()
  press(page.question().all((node) => node.textContent === 'Replace' && node.tagName === 'button')[0]!)
  await page.refuse('No.')
  assert.equal(page.refused(), 'No.')
  await page.later()
  page.press('Sync docs')
  assert.deepEqual([page.refused(), seen(page.question())], ['', true])
})

test('a refusal goes with another computer, and one that comes late for it is not shown or said', async () => {
  const page = await projectPage(fake.document)
  page.press('Sync docs')
  await page.refuse('No.')
  page.pick('web')
  page.pick('bot')
  await page.post('none', null)
  await page.later()
  assert.equal(page.refused(), '')
  page.press('Sync docs')
  page.pick('web')
  await page.post('none', null)
  page.part('pk-news').textContent = ''
  await page.refuse('Too late.')
  assert.equal(page.said(), '')
  page.pick('bot')
  await page.post('none', null)
  assert.deepEqual([page.refused(), off(page.button('Sync docs'))], ['', false])
})

test('an ok answer is over with the next Snapshot, and not with one before it', async () => {
  const page = await projectPage(fake.document)
  page.press('Sync docs')
  await page.next({})
  assert.equal(off(page.button('Syncing…')), true)
  await page.accept()
  assert.equal(off(page.button('Syncing…')), true)
  await page.next({})
  assert.equal(off(page.button('Sync docs')), false)
})

test('or after 2 s with none', async () => {
  const page = await projectPage(fake.document)
  page.press('Sync docs')
  await page.accept()
  await page.clock.advance(1999)
  assert.equal(off(page.button('Syncing…')), true)
  await page.clock.advance(1)
  assert.equal(off(page.button('Sync docs')), false)
})

test('a request is pending for its own computer alone', async () => {
  const other = space('web', { project: bot().project })
  const page = await projectPage(fake.document)
  await page.next({ spaces: [bot(), other] })
  page.press('Sync docs')
  page.pick('web')
  await page.post('none', null)
  assert.equal(off(page.button('Sync docs')), false)
  page.pick('bot')
  await page.post('none', null)
  assert.equal(off(page.button('Syncing…')), true)
})

test('a press that began on another computer, or another workspace, does nothing', async () => {
  const other = space('web', { project: bot().project })
  for (const change of [
    async (page: Awaited<ReturnType<typeof projectPage>>) => {
      page.pick('web')
      await page.post('none', null)
    },
    async (page: Awaited<ReturnType<typeof projectPage>>) => page.next({ focused: { ...APP, local: true } })
  ]) {
    const page = await projectPage(fake.document)
    await page.next({ spaces: [bot(), other] })
    const button = page.section().all((node) => node.tagName === 'button' && node.textContent === 'Sync docs')[0]!
    button.dispatch('pointerdown')
    await change(page)
    button.dispatch('click', { detail: 1 })
    assert.deepEqual(page.calls, [])
    fake.restore()
    fake = useFakeDocument()
  }
})

const elsewhere = () => bot({ synced: synced({ workspace: APP }) })
const ASKS = 'Replace app with docs on Build box? Everything in /workspace there is removed.'

test('another workspace is asked about in place of the buttons, with the focus on Cancel', async () => {
  const page = await projectPage(fake.document, elsewhere())
  page.press('Sync docs')
  assert.deepEqual([page.calls, page.labels(), seen(page.question())], [[], [], true])
  assert.equal(page.question().children[0]!.textContent, ASKS)
  assert.equal(fake.document.activeElement!.textContent, 'Cancel')
  const no = fake.document.activeElement!
  await page.later()
  press(no)
  assert.deepEqual([page.calls, page.labels()], [[], ['Sync docs']])
  assert.ok(fake.document.activeElement === page.button('Sync docs'))
  await page.later()
  page.press('Sync docs')
  await page.later()
  press(page.question().all((node) => node.textContent === 'Replace' && node.tagName === 'button')[0]!)
  assert.deepEqual(page.calls, [ran('sync', 'ws-docs')])
  assert.ok(fake.document.activeElement === page.button('Syncing…'))
})

const WITHDRAWS: [string, (page: Awaited<ReturnType<typeof projectPage>>) => Promise<void>][] = [
  ['another computer is on show', async (page) => (page.pick('web'), page.post('none', null))],
  ['the workspace in focus changes', async (page) => page.next({ focused: { id: 'ws-new', name: 'new', local: true } })],
  ['the one synced changes', async (page) => page.becomes(bot({ synced: synced({ workspace: { id: 'ws-old', name: 'old' } }) }))],
  ['the computer stops', async (page) => page.becomes(bot({ synced: synced({ workspace: APP }) }, { status: { kind: 'stopped' } }))],
  ['the person takes control', async (page) => page.becomes(bot({ synced: synced({ workspace: APP }) }, { lease: humanLease() }))],
  ['a job starts', async (page) => page.becomes(bot({ synced: synced({ workspace: APP }), job: job('checking') }))],
  ['contact is lost', async (page) => (page.offline(true), page.clock.advance(12_000))]
]
for (const [when, change] of WITHDRAWS) {
  test(`the question is withdrawn when ${when}`, async () => {
    const page = await projectPage(fake.document, elsewhere())
    page.press('Sync docs')
    await change(page)
    assert.equal(seen(page.question()), false)
    assert.deepEqual(page.calls, [])
  })
}

test('a question stands through a Snapshot that changes none of that', async () => {
  const page = await projectPage(fake.document, elsewhere())
  page.press('Sync docs')
  await page.next({})
  assert.equal(seen(page.question()), true)
})

test('it keeps nothing of one computer for the next', async () => {
  const page = await projectPage(fake.document, bot({ synced: synced() }))
  await page.next({ spaces: [bot({ synced: synced() }), web] })
  page.pick('web')
  await page.post('none', null)
  assert.equal(seen(page.section()), false)
})
