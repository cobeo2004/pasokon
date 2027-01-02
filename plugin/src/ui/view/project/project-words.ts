// What the project's two lines, buttons and reasons say, for both surfaces. Pure. What comes from
// the project, a workspace's name and the server's address, is put in as it is: a page writes it as
// text only.

import type { Project } from '../../../protocol.ts'
import { timeText } from '../words.ts'

export const NOT_SYNCED = 'Not synced yet'
export const SYNC = 'Sync'
export const RUN_SETUP = 'Run setup'
export const RUN_SETUP_AGAIN = 'Run setup again'
export const START_SERVER = 'Start server'
export const STOP_SERVER = 'Stop server'
export const DISMISS = 'Dismiss'
export const SHOW_OUTPUT = 'Show output'
export const SETUP_FINISHED = 'Setup finished'
export const MISTAKE = '.pasokon.json has a mistake'

/** What the pressed button reads until its request is over. A dismiss keeps its word. */
export const PENDING = { sync: 'Syncing…', setup: 'Starting setup…', start: 'Starting…', stop: 'Stopping…', cancel: 'Cancelling…' } as const

export const START_FIRST = 'Start this computer first'
export const HAND_BACK_FIRST = 'Hand back first'
export const OPEN_WORKSPACE_FIRST = 'Open a workspace on this Mac first'

/** What every sync does, said under the section. */
export const REPLACES =
  'Replaces the copied files in /workspace, also ones changed on this computer. Secret files such as .env are left out.'
export const agentsMaySync = (name: string): string => ` Agents on this computer can then sync ${name} again by themselves.`

export const syncName = (name: string, again: boolean): string => `${SYNC} ${name}${again ? ' again' : ''}`

export const replaceQuestion = (there: string, next: string, computer: string): { question: string; yes: string } => ({
  question: `Replace ${there} with ${next} on ${computer}? Everything in /workspace there is removed.`,
  yes: 'Replace'
})

const files = (count: number) => (count === 1 ? 'file' : 'files')

/** What `/workspace` holds, with the date on any other day than `now`'s. */
export function syncedText(synced: Project['synced'], locale: string, now: number): string {
  if (!synced) return NOT_SYNCED
  const { workspace, at, files: count } = synced
  const time = timeText(at, locale, { hour: 'numeric', minute: '2-digit' })
  const today = new Date(at).toDateString() === new Date(now).toDateString()
  const when = today ? `at ${time}` : `on ${timeText(at, locale, { day: 'numeric', month: 'short' })}, ${time}`
  return `Synced ${workspace.name} ${when}, ${count} ${files(count)}`
}

const STEPS = { checking: 'Checking what changed…', setup: 'Running setup…', starting: 'Starting the server…' }

function copying({ done, total }: NonNullable<Project['job']>): string {
  return done === null || total === null ? 'Copying files…' : `Copying ${done} of ${total} ${files(total)}…`
}

export function serverText({ state, url }: NonNullable<Project['server']>): string {
  if (state === 'exited') return 'The server stopped'
  return url === null ? 'The server is running' : `Server ready at ${url}`
}

/** What happens now: the job before the server, and null when nothing does. */
export function doingText({ job, server }: Project): string | null {
  if (!job) return server && serverText(server)
  const step = job.step === 'copying' ? copying(job) : STEPS[job.step]
  return job.by === 'agent' ? `${step} An agent started this.` : step
}

export const moreText = (count: number): string => `and ${count} more`
