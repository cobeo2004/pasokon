// The sidebar with a computer that has a project, for the tests of that section.

import type { Project, Snapshot, Space } from '../../protocol.ts'
import { done, fail } from '../core/result.ts'
import { SETTLE_MS } from '../panel/project/new-buttons.ts'
import { personInput } from '../view/project/person-request.ts'
import type { fakeDocument } from './fake-dom.ts'
import { buttons, press, read, seen } from './fake-surface.ts'
import { panelPage } from './panel-page.ts'
import { project, snapshot, space } from './snapshots.ts'

export const DOCS = { id: 'ws-docs', name: 'docs' }
export const APP = { id: 'ws-app', name: 'app' }

/** A computer named Build box, with this of a project. */
export const bot = (over: Partial<Project> = {}, extra: Partial<Space> = {}): Space =>
  space('bot', { name: 'Build box', project: project(over), ...extra })
export const web = space('web')

export const synced = (over: Partial<NonNullable<Project['synced']>> = {}) => ({
  workspace: DOCS,
  at: Date.now(),
  files: 412,
  bytes: 9000,
  ...over
})
export const job = (step: NonNullable<Project['job']>['step'], startedAt = 1) => ({
  step,
  by: 'person' as const,
  startedAt,
  done: null,
  total: null
})

/** What goes with a `project.run` of `bot`. */
export const ran = (op: string, workspaceId: string | null = null) => [
  'project.run',
  personInput({ spaceId: 'bot', op, workspaceId })
]

/** The sidebar with `bot` on show, `web` beside it and the workspace `docs` in focus. */
export async function projectPage(document: ReturnType<typeof fakeDocument>, first: Space = bot(), over: Partial<Snapshot> = {}) {
  const page = await panelPage(document, snapshot(1, { spaces: [first, web], focused: { ...DOCS, local: true }, ...over }))
  page.pick('bot')
  // A button that has just appeared takes no press.
  await page.clock.advance(SETTLE_MS)
  const section = () => page.body.all((node) => node.tagName === 'section' && node.className.split(' ').includes('pk-project'))[0]!
  const one = (name: string) => read(section(), name)[0] ?? ''
  return {
    ...page,
    section,
    button: (label: string) => buttons(section(), label)[0]!,
    /** The labels of the buttons on show, without the port's. */
    labels: () =>
      section()
        .all((node) => node.className.split(' ').includes('pk-project-actions'))
        .flatMap((row) => row.children.filter(seen).map((node) => node.textContent)),
    heading: () => section().children[0]!,
    synced: () => one('pk-project-synced'),
    doing: () => one('pk-project-doing'),
    reason: () => one('pk-project-reason'),
    refused: () => one('pk-project-refused'),
    question: () => section().all((node) => node.className === 'pk-confirm')[0]!,
    /** What the sidebar's live region holds. */
    said: () => page.part('pk-news').textContent,
    press: (label: string) => press(buttons(section(), label)[0]!),
    /** The worker posts `bot` as it is now, and its new buttons have been there long enough. */
    becomes: async (next: Space) => {
      await page.next({ spaces: [next, web] })
      await page.clock.advance(SETTLE_MS)
    },
    /** Long enough for a button that has just appeared to take a press. */
    later: () => page.clock.advance(SETTLE_MS),
    /** The same, with its new buttons just appeared. */
    arrives: (next: Space) => page.next({ spaces: [next, web] }),
    accept: () => page.answer(done(null)),
    refuse: (message: string) => page.answer(fail('backend_failed', message))
  }
}
