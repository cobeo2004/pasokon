// The approval card in the full tab: over the picture, behind a question, for any computer.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../testing/fake-dom.ts'
import { press, seen, withClass } from '../testing/fake-surface.ts'
import { approval, humanLease, snapshot, space, vault } from '../testing/snapshots.ts'
import { naming, tabPage } from '../testing/tab-page.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/** Waits for longer than any test runs. */
const asked = (over: Parameters<typeof approval>[0] = {}) => approval({ expiresAt: Date.now() + 600_000, ...over })
const spaces = [space('app', { name: 'Build box' }), space('docs', { name: 'Docs box' })]

/** A page whose observers a test runs, as the browser would after a change. */
async function on(approvals = [asked()], list = spaces) {
  const observers: (() => void)[] = []
  const view = {
    MutationObserver: class {
      constructor(changed: () => void) {
        observers.push(changed)
      }
      observe() {}
      disconnect() {}
    }
  }
  const page = await tabPage(fake.document, snapshot(1, { spaces: list, vault: vault({ approvals }) }), { view })
  return { ...page, mutate: () => observers.forEach((changed) => changed()) }
}

const one = (name: string) => fake.document.body.all((node) => node.className.split(' ').includes(name))[0]!
const card = () => one('pk-approval')
const inert = (node: FakeElement) => Boolean((node as unknown as { inert?: boolean }).inert)
const inside = (node: FakeElement, name: string) => {
  for (let at: FakeElement | null = node; at; at = at.parent) if (at.className.split(' ').includes(name)) return true
  return false
}

test('the card lies over the picture and beside it, never in it, with its words in the tab’s own region', async () => {
  const page = await on()
  assert.equal(seen(card()), true)
  assert.equal(inside(card(), 'pk-tab-body'), true)
  assert.equal(inside(card(), 'pk-tab-stage'), false, 'so that a press on it never reaches the picture')
  assert.equal(inside(one('pk-approval-news'), 'pk-tab-stage') || inside(one('pk-approval-news'), 'pk-approval'), false)
  assert.equal(one('pk-approval-news').textContent, 'An agent on Build box asks to use Staging login')
  assert.equal(inert(one('pk-screen')), false, 'the picture stays usable')
  assert.equal(page.button('Show Docs box'), undefined)
})

test('it shows for a computer the tab is not on, with no button to show that one', async () => {
  const page = await on([asked({ spaceId: 'docs' })])
  assert.equal(withClass(fake.document.body, 'pk-approval-title')[0]!.textContent, 'An agent on Docs box asks to use a credential')
  assert.equal(page.button('Show Docs box'), undefined)
})

test('and with no computer on show', async () => {
  const page = await on()
  await page.file(naming('gone'))
  assert.equal(seen(one('pk-tab-stage')), false)
  assert.equal(seen(card()), true)
})

test('with no vault the tab is as before', async () => {
  await tabPage(fake.document, snapshot(1, { spaces }))
  assert.equal(seen(card()), false)
  assert.equal(one('pk-approval-news').textContent, '')
})

for (const [what, ask, over] of [
  ['More’s question', (page: Awaited<ReturnType<typeof on>>) => (press(page.button('More')), press(page.button('Reset…'))), {}],
  ['the picture’s question', (page: Awaited<ReturnType<typeof on>>) => press(page.button('Stop')), { status: { kind: 'suspended', why: 'person' } as const }]
] as const) {
  test(`the card waits behind ${what}, and its buttons are new as it comes out`, async () => {
    const page = await on([asked()], [space('app', { name: 'Build box', ...over }), spaces[1]!])
    await page.clock.advance(1_000)
    ask(page)
    page.mutate()
    assert.equal(inert(card()), true)
    press(page.button('Cancel', one(what === 'More’s question' ? 'pk-tab-question' : 'pk-view')))
    page.mutate()
    assert.equal(inert(card()), false)
    press(page.button('Deny'))
    assert.deepEqual(page.calls.filter(([name]) => name === 'credential.answer'), [])
    await page.clock.advance(1_000)
    press(page.button('Deny'))
    await page.clock.advance(0)
    assert.equal(page.calls.filter(([name]) => name === 'credential.answer').length, 1)
  })
}

test('keys go on to a computer the person controls while a card comes', async () => {
  const page = await on([], [space('app', { name: 'Build box', lease: humanLease() }), spaces[1]!])
  const canvas = one('pk-canvas')
  canvas.focus()
  await page.next({ vault: vault({ approvals: [asked()] }) })
  assert.equal(seen(card()), true)
  assert.equal(fake.document.activeElement === canvas, true)
})
