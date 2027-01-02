// The approval card over a fake surface: a test changes the Snapshot, answers by hand and moves the
// clock. There is no layout, so a test says where a button is or what lies over it.

import type { Approval, Lease, Space } from '../../protocol.ts'
import { createApproval, FIRST_MS } from '../view/approval/approval.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { buttons, fakeSurface, off, press, seen, withClass } from './fake-surface.ts'
import { agentLease, snapshot, space, vault } from './snapshots.ts'

export { FIRST_MS }

export function approvalRig(document: ReturnType<typeof fakeDocument>, { sidebar = false } = {}) {
  let mutated = () => {}
  document.defaultView.MutationObserver = class {
    constructor(changed: () => void) {
      mutated = changed
    }
    observe(_target: unknown, _options: unknown) {}
    disconnect() {}
  }
  const fake = fakeSurface(document, snapshot(1))
  /** The computer on show, as the sidebar's surface has it. */
  const onShow: { space?: Space } = {}
  Object.defineProperty(fake.surface, 'space', { get: () => onShow.space })
  const said: string[] = []
  const asked: string[] = []
  let rested = 0
  const card = createApproval(fake.surface, {
    say: (text) => said.push(text),
    rest: () => void rested++,
    show: sidebar ? (spaceId) => void asked.push(spaceId) : undefined,
    now: fake.clock.now
  })
  document.body.append(card.element as never)
  const root = card.element as unknown as FakeElement

  let rev = 1
  let lease: Lease = agentLease()
  let approvals: Approval[] = []
  function draw(lost = false): void {
    fake.store.lost = lost
    const spaces = [space('app', { name: 'Build box', lease }), space('docs', { name: 'Docs box' })]
    fake.store.snapshot = snapshot(++rev, { spaces, vault: vault({ approvals }) })
    card.update()
  }

  const button = (label: string) => buttons(root, label)[0]!
  /** The text on show of the first element with this class, or null. */
  const text = (name: string) => withClass(root, name)[0]?.textContent ?? null

  return {
    ...fake,
    card,
    root,
    said,
    asked,
    onShow,
    rested: () => rested,
    button,
    text,
    title: () => withClass(root, 'pk-approval-title')[0]!,
    seen: () => seen(root),
    /** The labels of the buttons on show that are on. */
    on: () => root.all((node) => node.tagName === 'button' && seen(node) && !off(node)).map((node) => node.textContent),
    /** A Snapshot with these waiting. */
    see(next: Approval[], now: { lease?: Lease; lost?: boolean } = {}): void {
      approvals = next
      lease = now.lease ?? lease
      draw(now.lost)
    },
    /** These waiting, and their first second over. */
    async ready(next: Approval[]): Promise<void> {
      approvals = next
      draw()
      await fake.clock.advance(FIRST_MS)
    },
    later: () => fake.clock.advance(FIRST_MS),
    press: (label: string) => press(button(label)),
    /** A mouse's press: `detail` says which click of a double-click it is. */
    click(label: string, detail = 1): void {
      const target = button(label)
      target.dispatch('pointerdown')
      target.dispatch('click', { detail })
    },
    /** As the browser reports a change to the page that no draw of the card made. */
    mutate: () => mutated(),
    /** The answers asked of the worker. */
    sent: () => fake.calls.filter(([name]) => name === 'credential.answer').map(([, input]) => input)
  }
}
