// The agent's words, on both pages: what it calls itself and what it asks the use for stand in the
// card's own box and nowhere else. Neither reaches a log, storage, an attribute, a title, a live
// region, an error line or a request. Made-up values, and no assertion prints one.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { press, seen, withClass } from '../../testing/fake-surface.ts'
import { panelPage } from '../../testing/panel-page.ts'
import { approval, snapshot, space, vault } from '../../testing/snapshots.ts'
import { tabPage } from '../../testing/tab-page.ts'
import { written } from '../../testing/written.ts'
import { FIRST_MS } from './approval.ts'

const LABEL = 'made-up-label-5b2e'
const TARGET = 'made-up-target-91c3'
const LONG = `${TARGET} ${'x'.repeat(300)} ${TARGET}-end`

const ask = (id: string) => approval({ id, agentLabel: LABEL, target: { kind: 'command', text: LONG } })
const leaked = (text: string) => text.includes(LABEL) || text.includes(TARGET)

/** The elements that hold the agent's words where they may not: in the box, only as its text. */
function outside(node: FakeElement, inBox = false): number {
  const box = inBox || node.className.split(' ').includes('pk-approval-values')
  const { parent, ownerDocument, children, own, ...rest } = node as unknown as Record<string, unknown>
  const texts = Object.values(rest).flatMap((held) =>
    held instanceof Map ? [...held.values()] : held && typeof held === 'object' ? Object.values(held) : [held]
  )
  if (!box) texts.push(own)
  const here = texts.some((text) => typeof text === 'string' && leaked(text)) ? 1 : 0
  return node.children.reduce((sum, child) => sum + outside(child, box), here)
}

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

for (const [name, open] of [['sidebar', panelPage], ['tab', tabPage]] as const) {
  test(`${name}: through every state of a card, the agent's words stay in its box`, async () => {
    const lines = await written(async () => {
      const spaces = [space('app')]
      const on = await open(fake.document, snapshot(1, { spaces, vault: vault({ approvals: [ask('a1')] }) }))
      const card = () => withClass(fake.document.body, 'pk-approval')[0]!
      const button = async (label: string) => {
        await on.clock.advance(FIRST_MS)
        press(on.button(label, card()))
        await on.clock.advance(0)
      }
      const clean = (step: string) => {
        assert.equal(outside(fake.document.body), 0, `${step}: on the page`)
        assert.equal(leaked(JSON.stringify(on.calls)), false, `${step}: in a request`)
        assert.equal(leaked(JSON.stringify([...on.secrets])), false, `${step}: in the store`)
      }
      const said = () => fake.document.body.all((node) => node.className.includes('news')).map((node) => node.textContent).join(' ')

      clean('shown')
      // So that the walk above is known to find them where they are.
      assert.equal(seen(card()) && leaked(card().textContent), true)
      assert.equal(said().includes('asks to use Staging login'), true)
      await button('Show all')
      clean('whole')
      await button('Allow once')
      clean('pending')
      await on.answer(fail('backend_failed', 'The desktop did not answer.'))
      clean('refused')
      await button('Deny')
      // As Orca ends one that took too long.
      await on.answer(Promise.reject(new Error('timeout')))
      clean('unanswered')
      await on.next({ vault: vault({ approvals: [] }) })
      clean('ended')
      await on.next({ vault: vault({ approvals: [ask('a2')] }) })
      await button('Show all')
      await button('Allow for this session')
      await on.answer(done(null))
      clean('answered')
      assert.deepEqual(on.calls.filter(([n]) => n === 'credential.answer').length, 3)
    })
    assert.equal(lines.filter(leaked).length, 0)
  })
}
