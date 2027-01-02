// A press held down while a Snapshot changes what its button stands for does nothing, and what was
// asked or refused does not outlive what it was about.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Project } from '../../../protocol.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { press, read, seen } from '../../testing/fake-surface.ts'
import { APP, bot, DOCS, job, projectPage, ran, synced } from '../../testing/project-page.ts'
import { project, snapshot, space } from '../../testing/snapshots.ts'
import { tabPage } from '../../testing/tab-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const manifest = (previewPort: number | null = null) => ({ kind: 'ok' as const, previewPort, start: true })
const failure = (message: string) => ({ code: 'setup_failed' as const, message, details: [], output: true })
const APP_TOO = { id: 'ws-app-2', name: 'app' }

const HELD: [string, Partial<Project>, Partial<Project>][] = [
  ['Allow', { manifest: manifest(5173) }, { manifest: manifest(5432) }],
  ['Stop allowing', { port: 5173 }, { port: 5432 }],
  ['Cancel', { job: job('copying', 1) }, { job: job('setup', 2) }],
  ['Dismiss', { failure: failure('First.') }, { failure: failure('Second.') }]
]

for (const [label, before, after] of HELD) {
  for (const key of [false, true]) {
    test(`${label}, held by ${key ? 'key' : 'pointer'} while it comes to stand for another one, sends nothing`, async () => {
      const page = await projectPage(fake.document, bot(before))
      const held = page.button(label)
      held.dispatch(key ? 'keydown' : 'pointerdown', key ? { key: ' ' } : {})
      await page.arrives(bot(after))
      held.dispatch('click', { detail: key ? 0 : 1 })
      assert.deepEqual(page.calls, [])
      page.press(label)
      assert.equal(page.calls.length, 1)
    })
  }
}

test('Cancel stays the same button while its job goes on', async () => {
  const page = await projectPage(fake.document, bot({ job: job('copying') }))
  const cancel = page.button('Cancel')
  cancel.dispatch('pointerdown')
  await page.arrives(bot({ job: job('setup') }))
  cancel.dispatch('click', { detail: 1 })
  assert.deepEqual(page.calls, [ran('cancel')])
})

test('the question goes when another workspace of the same name is the one that would be removed', async () => {
  const page = await projectPage(fake.document, bot({ synced: synced({ workspace: APP }) }))
  page.press('Sync docs')
  await page.becomes(bot({ synced: synced({ workspace: APP }) }))
  assert.equal(seen(page.question()), true)
  await page.becomes(bot({ synced: synced({ workspace: APP_TOO }) }))
  assert.equal(seen(page.question()), false)
})

test('the same in the tab, where Cancel for another job is another item', async () => {
  const box = (over: Partial<Project>) => space('app', { name: 'Build box', project: project(over) })
  const page = await tabPage(fake.document, snapshot(1, { spaces: [box({ synced: synced({ workspace: APP }) })], focused: { ...DOCS, local: true } }))
  const menu = () => page.body.all((node) => node.className === 'pk-menu' && node.children[0]!.textContent === 'Project')[0]!
  const first = () => menu().children[1]!.children[0]! as FakeElement
  const asked = () => page.part('pk-tab-question').all((node) => node.className === 'pk-confirm' && !node.hidden).length
  press(menu().children[0]!)
  press(first())
  assert.equal(asked(), 1)
  await page.next({ spaces: [box({ synced: synced({ workspace: APP_TOO }) })] })
  assert.equal(asked(), 0)
  await page.next({ spaces: [box({ job: job('copying', 1) })] })
  const one = first()
  await page.next({ spaces: [box({ job: job('setup', 1) })] })
  assert.equal(first() === one, true)
  await page.next({ spaces: [box({ job: job('setup', 2) })] })
  assert.equal(first() === one, false)
})

test('a refused port that was allowed all the same is no longer refused', async () => {
  const page = await projectPage(fake.document, bot({ manifest: manifest(5173) }))
  page.press('Allow')
  await page.refuse('It took too long.')
  assert.deepEqual(read(page.section(), 'pk-port-error'), ['It took too long.'])
  await page.becomes(bot({ manifest: manifest(5173), port: 5173 }))
  assert.deepEqual(read(page.section(), 'pk-port-error'), [])
})

test('a Cancel that came too late says what the job achieved, not that it was refused', async () => {
  const page = await projectPage(fake.document, bot({ job: job('setup') }))
  page.press('Cancel')
  await page.becomes(bot({ synced: synced(), ready: true }))
  await page.refuse('Nothing runs there now.')
  assert.deepEqual([page.said(), page.refused()], ['Setup finished', 'Nothing runs there now.'])
})

test('as pasokon stops being ready the focus goes from the section to Setup', async () => {
  const page = await projectPage(fake.document)
  page.button('Sync docs').focus()
  await page.next({ health: { state: 'blocked', checks: [] } })
  await page.clock.advance(5000)
  assert.equal(seen(page.section()), false)
  assert.equal(fake.document.activeElement?.textContent, "pasokon isn't ready yet")
})
