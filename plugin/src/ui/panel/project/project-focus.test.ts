// Where the focus goes in the Project section as its buttons change, and what is said aloud.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { bot, job, projectPage, synced, web } from '../../testing/project-page.ts'
import { space } from '../../testing/snapshots.ts'
import { syncedText } from '../../view/project/project-words.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const OK = { kind: 'ok' as const, previewPort: null, start: true }
const server = { state: 'running' as const, url: 'http://localhost:5173' }
const failure = { code: 'setup_failed' as const, message: 'Setup failed.', details: ['npm ci: exit 1'], output: true }
type Page = Awaited<ReturnType<typeof projectPage>>
const onHeading = (page: Page) => fake.document.activeElement === page.heading()

test('a button that goes from under the focus leaves it on the heading: Sync, then Cancel', async () => {
  const page = await projectPage(fake.document)
  page.press('Sync docs')
  await page.becomes(bot({ job: job('checking') }))
  assert.ok(onHeading(page))
  page.press('Cancel')
  await page.accept()
  await page.becomes(bot())
  assert.ok(onHeading(page))
})

test('so does one that goes with its job’s end, and a Dismiss with its failure', async () => {
  const page = await projectPage(fake.document, bot({ synced: synced(), manifest: OK, ready: true }))
  page.button('Start server').focus()
  await page.becomes(bot({ synced: synced(), manifest: OK, ready: true, server }))
  assert.ok(onHeading(page))
  await page.becomes(bot({ failure }))
  page.button('Dismiss').focus()
  await page.becomes(bot())
  assert.ok(onHeading(page))
})

test('a button that stays keeps it, off or with another word', async () => {
  const page = await projectPage(fake.document, bot({ manifest: OK, synced: synced() }))
  const setup = page.button('Run setup')
  setup.focus()
  await page.becomes(bot({ manifest: OK, synced: synced(), ready: true }))
  assert.ok(fake.document.activeElement === setup)
  assert.equal(setup.textContent, 'Run setup again')
})

test('with the computer on show changed, it goes to the new one’s name', async () => {
  const other = space('web', { project: bot().project })
  const page = await projectPage(fake.document)
  await page.next({ spaces: [bot(), other] })
  page.button('Sync docs').focus()
  await page.next({ spaces: [other] })
  assert.equal(fake.document.activeElement!.textContent, 'web')
})

test('as its computer stops, the section goes and the focus is put on the name', async () => {
  const page = await projectPage(fake.document)
  page.button('Sync docs').focus()
  await page.becomes(bot({}, { status: { kind: 'stopped' } }))
  assert.equal(fake.document.activeElement!.textContent, 'Build box')
})

test('a question withdrawn while it holds the focus leaves it on the heading', async () => {
  const page = await projectPage(fake.document, bot({ synced: synced({ workspace: { id: 'ws-app', name: 'app' } }) }))
  page.press('Sync docs')
  await page.next({ focused: { id: 'ws-new', name: 'new', local: true } })
  assert.ok(onHeading(page))
})

test('a sync that ends is said as line 1, a setup as Setup finished, a start as the server line', async () => {
  const page = await projectPage(fake.document)
  await page.becomes(bot({ job: job('copying') }))
  assert.equal(page.said(), '')
  const done = synced()
  await page.becomes(bot({ synced: done }))
  assert.equal(page.said(), syncedText(done, 'en-AU', Date.now()))
  await page.becomes(bot({ synced: done, job: job('setup', 2) }))
  await page.becomes(bot({ synced: done, ready: true }))
  assert.equal(page.said(), 'Setup finished')
  await page.becomes(bot({ synced: done, ready: true, job: job('starting', 3) }))
  await page.becomes(bot({ synced: done, ready: true, server }))
  assert.equal(page.said(), 'Server ready at http://localhost:5173')
})

test('a new failure is said by its message', async () => {
  const page = await projectPage(fake.document)
  await page.becomes(bot({ failure }))
  assert.equal(page.said(), 'Setup failed.')
})

test('nothing of a computer that is not on show, then or later', async () => {
  const page = await projectPage(fake.document)
  await page.becomes(bot({ job: job('setup') }))
  page.pick('web')
  await page.post('none', null)
  await page.next({ spaces: [bot({ ready: true, failure }), web] })
  page.pick('bot')
  await page.post('none', null)
  assert.equal(page.said(), '')
})

test('nothing of a job this page cancelled', async () => {
  const page = await projectPage(fake.document, bot({ ready: true }))
  await page.becomes(bot({ ready: true, job: job('setup') }))
  page.press('Cancel')
  await page.becomes(bot({ ready: true }))
  await page.accept()
  assert.equal(page.said(), '')
})
