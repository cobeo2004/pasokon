// A button that has just appeared takes no press: the second click of a double-click, and of Enter
// pressed twice, reaches neither what stood there nor what stands there now.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, off, press, seen } from '../../testing/fake-surface.ts'
import { APP, bot, job, projectPage, ran, synced } from '../../testing/project-page.ts'
import { SETTLE_MS } from './new-buttons.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const OK = { kind: 'ok' as const, previewPort: null, start: true }
/** A mouse's click: the press, then the click a browser counts as the first. */
function click(button: FakeElement): void {
  button.dispatch('pointerdown')
  button.dispatch('click', { detail: 1 })
}

test('Cancel takes no press that begins in its first 500 ms, and looks like any button', async () => {
  const page = await projectPage(fake.document)
  page.press('Sync docs')
  await page.accept()
  await page.arrives(bot({ job: job('checking') }))
  const cancel = page.button('Cancel')
  click(cancel)
  await page.clock.advance(SETTLE_MS - 1)
  click(cancel)
  assert.deepEqual([page.calls, off(cancel), page.said()], [[ran('sync', 'ws-docs')], false, ''])
  await page.clock.advance(1)
  click(cancel)
  assert.deepEqual(page.calls, [ran('sync', 'ws-docs'), ran('cancel')])
})

test('and Sync, come back in Cancel’s place, takes none either, so no copy is started', async () => {
  const page = await projectPage(fake.document, bot({ job: job('checking') }))
  click(page.button('Cancel'))
  await page.accept()
  await page.arrives(bot())
  click(page.button('Sync docs'))
  assert.deepEqual(page.calls, [ran('cancel')])
  await page.later()
  click(page.button('Sync docs'))
  assert.deepEqual(page.calls, [ran('cancel'), ran('sync', 'ws-docs')])
})

test('a press that began too soon stays nothing however late it is let go, by pointer or by key', async () => {
  const page = await projectPage(fake.document)
  await page.arrives(bot({ job: job('checking') }))
  const cancel = page.button('Cancel')
  cancel.dispatch('pointerdown')
  await page.clock.advance(SETTLE_MS * 2)
  cancel.dispatch('click', { detail: 1 })
  assert.deepEqual(page.calls, [])
  await page.arrives(bot())
  const sync = page.button('Sync docs')
  sync.dispatch('keydown', { key: 'Enter' })
  sync.dispatch('click', { detail: 0 })
  assert.deepEqual(page.calls, [])
  await page.later()
  sync.dispatch('keydown', { key: 'Enter' })
  sync.dispatch('click', { detail: 0 })
  assert.deepEqual(page.calls, [ran('sync', 'ws-docs')])
})

test('a button that stayed, with another word, takes a press at once', async () => {
  const page = await projectPage(fake.document, bot({ synced: synced(), manifest: OK }))
  await page.arrives(bot({ synced: synced(), manifest: OK, ready: true }))
  click(page.button('Run setup again'))
  assert.deepEqual(page.calls, [ran('setup', 'ws-docs')])
})

test('the question’s two buttons are new as it opens, and what comes back as it closes', async () => {
  const page = await projectPage(fake.document, bot({ synced: synced({ workspace: APP }) }))
  page.press('Sync docs')
  const yes = () => buttons(page.question(), 'Replace')[0]!
  const no = () => buttons(page.question(), 'Cancel')[0]!
  click(yes())
  press(no())
  assert.deepEqual([page.calls, seen(page.question())], [[], true])
  await page.later()
  press(no())
  page.press('Sync docs')
  assert.equal(seen(page.question()), false, 'not asked again by the same double-click')
  await page.later()
  page.press('Sync docs')
  await page.later()
  click(yes())
  assert.deepEqual(page.calls, [ran('sync', 'ws-docs')])
})

test('the port’s button and a failure’s are new as they appear', async () => {
  const page = await projectPage(fake.document)
  const failure = { code: 'sync_failed' as const, message: 'Broke.', details: [], output: false }
  await page.arrives(bot({ port: 5173, failure }))
  click(page.button('Stop allowing'))
  click(page.button('Dismiss'))
  assert.deepEqual(page.calls, [])
  await page.later()
  click(page.button('Dismiss'))
  assert.deepEqual(page.calls, [ran('dismiss')])
})

test('on another computer the same button is another one', async () => {
  const other = { ...bot(), id: 'web', name: 'web' }
  const page = await projectPage(fake.document)
  await page.next({ spaces: [bot(), other] })
  page.pick('web')
  await page.post('none', null)
  const sent = () => page.calls.filter(([name]) => name === 'project.run').length
  click(page.button('Sync docs'))
  assert.equal(sent(), 0)
  await page.later()
  click(page.button('Sync docs'))
  assert.equal(sent(), 1)
})
