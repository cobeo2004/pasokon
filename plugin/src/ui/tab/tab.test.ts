// Where the full tab's focus is once its file names another computer: never on a control of the old one.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../testing/fake-dom.ts'
import { press } from '../testing/fake-surface.ts'
import { agentLease, humanLease, remoteSpace, snapshot, space } from '../testing/snapshots.ts'
import { naming, tabPage } from '../testing/tab-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

type Page = Awaited<ReturnType<typeof tabPage>>

const held = { lease: humanLease(2) }
const on = (over = {}) => tabPage(fake.document, snapshot(1, { spaces: [space('app', over), space('docs', over)] }))
const focus = () => fake.document.activeElement
const picture = (page: Page) => page.body.all((node) => node.className === 'pk-canvas')[0]!

const AT: Record<string, { over?: object; find: (page: Page) => FakeElement | void }> = {
  'Take Control': { find: (page) => page.button('Take Control') },
  'the picture': { find: picture },
  'Hand Back': { over: held, find: (page) => page.button('Hand Back') },
  More: { find: (page) => page.button('More') },
  'an open More menu': { find: (page) => press(page.button('More')) },
  'a question More asked': { find: (page) => (press(page.button('More')), press(page.button('Reset…'))) },
  'an open Send keys menu': { over: held, find: (page) => press(page.button('Send keys')) },
  'an open Clipboard menu': { over: held, find: (page) => press(page.button('Clipboard')) }
}

for (const [what, { over, find }] of Object.entries(AT)) {
  test(`a focus on ${what} goes to the new computer's name as the file moves`, async () => {
    const page = await on(over)
    const found = find(page)
    if (found) found.focus()
    await page.file(naming('docs'))
    assert.equal(page.name().textContent, 'docs')
    assert.ok(focus() === page.name())
    assert.equal(page.name().tabIndex, -1)
  })
}

test('a note closed by the file moving leaves the focus on the strip’s words', async () => {
  const page = await on(held)
  press(page.button('Hand Back'))
  await page.file(naming('docs'))
  assert.equal(focus()!.className, 'pk-strip-text')
})

test('with no computer to show, the focus is blurred', async () => {
  const page = await on()
  picture(page).focus()
  await page.file('not a computer')
  assert.ok(focus() === fake.document.body)
})

test('another Snapshot of the same computer moves nothing', async () => {
  const page = await on()
  const take = page.button('Take Control')
  take.focus()
  await page.next({ spaces: [space('app', { lease: agentLease(2) }), space('docs')] })
  await page.file(naming('app'))
  assert.ok(focus() === take)
})

for (const [what, ask, change] of [
  ['More’s Reset question', (page: Page) => (press(page.button('More')), press(page.button('Reset…'))), { can: { ...space('app').can, reset: false } }],
  ['the picture’s Stop question', (page: Page) => press(page.button('Stop')), { status: { kind: 'running' } as const }]
] as const) {
  test(`${what}, withdrawn by itself, leaves the focus on the computer’s name`, async () => {
    const paused = { status: { kind: 'suspended', why: 'person' } as const }
    const page = await on(paused)
    ask(page)
    await page.next({ spaces: [space('app', { ...paused, ...change }), space('docs', paused)] })
    assert.ok(focus() === page.name())
  })
}

for (const [what, find] of [
  ['More', (page: Page) => page.button('More').focus()],
  ['an open More menu', (page: Page) => press(page.button('More'))]
] as const) {
  test(`a focus on ${what} goes to the name as the file moves to a remote computer, which has no More`, async () => {
    const page = await tabPage(fake.document, snapshot(1, { spaces: [space('app'), remoteSpace('far')] }))
    find(page)
    await page.file(naming('far'))
    // `assert.equal` on a fake element takes minutes to print it when it fails.
    assert.ok(!page.button('More'))
    assert.ok(focus() === page.name())
    await page.file(naming('app'))
    assert.ok(page.button('More'))
  })
}
