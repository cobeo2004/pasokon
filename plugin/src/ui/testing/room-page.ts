// The No room list on a page, for its tests: three computers, with the first one off.

import type { Failure, Space } from '../../protocol.ts'
import { createNoRoom } from '../panel/no-room/no-room.ts'
import type { FakeElement, fakeDocument } from './fake-dom.ts'
import { buttons, fakeSurface, read, seen, withClass } from './fake-surface.ts'
import { snapshot, space } from './snapshots.ts'

export const app = space('app', { status: { kind: 'stopped' } })
export const web = space('web')
export const bot = space('bot')
export const full: Failure = { code: 'space_limit_reached', message: 'Too many.' }
export const short: Failure = { code: 'not_enough_memory', message: 'This needs 2 GB more.' }
const at = (spaces: Space[], count = 2) => snapshot(1, { spaces, running: { count, max: 2 } })

export function roomPage(document: ReturnType<typeof fakeDocument>, spaces = [app, web, bot]) {
  const host = fakeSurface(document, at(spaces))
  const said: string[] = []
  let elsewhere = 0
  const made = createNoRoom(host.surface, { say: (text) => void said.push(text), onClosed: () => void elsewhere++ })
  const element = made.element as unknown as FakeElement
  const outside = document.createElement('button')
  document.body.append(outside, element)
  made.update()
  return {
    ...host,
    made,
    element,
    outside,
    said,
    elsewhere: () => elsewhere,
    button: (label: string) => buttons(element, label)[0]!,
    heading: () => withClass(element, 'pk-part-heading')[0]!,
    text: () => (seen(element) ? read(element, 'pk-part-heading')[0]! : null),
    names: () => read(element, 'pk-room-name'),
    next(next: Space[], count?: number) {
      host.store.snapshot = at(next, count)
      made.update()
    },
    refuseStart(error: Failure = full, options?: { focus: boolean }) {
      return made.offer({ kind: 'run', spaceId: 'app', op: 'start' }, error, options)
    },
    /** The question on show, and its Cancel and yes. */
    question() {
      const [box] = withClass(element, 'pk-confirm')
      if (!box) return null
      const [no, yes] = box.children[1]!.children
      return { text: box.children[0]!.textContent, no: no!, yes: yes! }
    }
  }
}
