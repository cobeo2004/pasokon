// What a computer's project shows and what can be pressed, the same on both surfaces. Pure.

import type { PluginRequestInput } from 'orca'
import type { Project, Snapshot, Space } from '../../../protocol.ts'
import { CANCEL, LOST_CONTACT, NOT_READY_WHY } from '../words.ts'
import {
  agentsMaySync,
  DISMISS,
  doingText,
  HAND_BACK_FIRST,
  MISTAKE,
  moreText,
  OPEN_WORKSPACE_FIRST,
  PENDING,
  REPLACES,
  replaceQuestion,
  RUN_SETUP,
  RUN_SETUP_AGAIN,
  START_FIRST,
  START_SERVER,
  STOP_SERVER,
  SYNC,
  syncedText,
  syncName
} from './project-words.ts'

export type ProjectOp = PluginRequestInput<'project.run'>['op']

export type ProjectInput = {
  space: Space
  focused: Snapshot['focused']
  lost: boolean
  ready: boolean
  /** pasokon has only just stopped being ready. */
  settling: boolean
  /** The request on its way for this computer. */
  pending: ProjectOp | null
  locale: string
  now: number
}

export type ProjectButton = {
  op: ProjectOp
  label: string
  /** What goes with the press: the workspace the button showed, or null. */
  workspaceId: string | null
  /** What the press would act on, as shown: a press that began on something else does nothing. */
  on: string
  off: boolean
  /** Why it is off, for where each one says its own. Null while it is on, or only waits. */
  why: string | null
  /** Asked before the press goes. */
  question: { question: string; yes: string } | null
}

/** A mistake's or a failure's details: the first five, and how many are left. */
export type Listed = { details: string[]; more: string | null }

export type ProjectFailure = Listed & {
  message: string
  /** There is output to show. */
  output: boolean
  outputOff: boolean
  dismiss: ProjectButton
}

export type ProjectModel = {
  /** Line 1: what was copied. */
  synced: string
  /** Line 2: what happens now. */
  doing: string | null
  buttons: ProjectButton[]
  /** Why what is off is off. */
  reason: string | null
  failure: ProjectFailure | null
  /** The manifest's mistake, where no failure stands. */
  mistake: Listed | null
  /** Run setup, off, while the manifest has a mistake: for a surface that keeps it in its place. */
  mistakenSetup: ProjectButton | null
  /** What a sync does. */
  about: string
}

const SHOWN = 5
/** What the person's control holds back. The rest stays on. */
const HELD_BACK: readonly ProjectOp[] = ['sync', 'setup', 'start']

/** One failure, told from another. */
export const failureKey = (failure: Project['failure']) =>
  failure && JSON.stringify([failure.code, failure.message, failure.details])

const listed = (details: string[]): Listed => ({
  details: details.slice(0, SHOWN),
  more: details.length > SHOWN ? moreText(details.length - SHOWN) : null
})

/** The workspace a sync would copy, and the one a setup would run. */
export function workspacesOf(space: Space, focused: Snapshot['focused']) {
  const inFocus = focused?.local ? { id: focused.id, name: focused.name } : null
  return {
    forSync: space.workspace ?? inFocus,
    forSetup: space.workspace ?? space.project?.synced?.workspace ?? null
  }
}

export function projectModel(input: ProjectInput): ProjectModel | null {
  const { space, focused, lost, ready, settling, pending, locale, now } = input
  const project: Project | null = space.project
  if (!project) return null
  const { synced, manifest, job, server } = project
  const { forSync, forSetup } = workspacesOf(space, focused)

  const quiet = settling && !lost
  const group = lost ? LOST_CONTACT : !ready ? NOT_READY_WHY : space.status.kind !== 'running' ? START_FIRST : null
  const held = space.lease.owner === 'human'
  const allOff = quiet || group !== null || pending !== null

  function button(op: ProjectOp, label: string, workspaceId: string | null = null): ProjectButton {
    const words = op === pending && op !== 'dismiss' ? PENDING[op] : label
    const holds = held && HELD_BACK.includes(op)
    const unopened = op === 'sync' && !forSync
    const why = group ?? (holds ? HAND_BACK_FIRST : unopened ? OPEN_WORKSPACE_FIRST : null)
    return { op, label: words, workspaceId, on: workspaceId ?? '', off: allOff || holds || unopened, why, question: null }
  }

  function sync(): ProjectButton {
    const label = forSync ? syncName(forSync.name, synced?.workspace.id === forSync.id) : SYNC
    const made = button('sync', label, forSync?.id ?? null)
    if (forSync && synced && synced.workspace.id !== forSync.id) {
      // Two workspaces can have one name, which the question alone would not tell apart.
      made.on += `>${synced.workspace.id}`
      made.question = replaceQuestion(synced.workspace.name, forSync.name, space.name)
    }
    return made
  }

  function idle(): ProjectButton[] {
    const found = [sync()]
    if (manifest?.kind === 'ok' && forSetup) {
      found.push(button('setup', project!.ready ? RUN_SETUP_AGAIN : RUN_SETUP, forSetup.id))
    }
    if (server?.state === 'running') found.push(button('stop', STOP_SERVER))
    else if (manifest?.kind === 'ok' && manifest.start && project!.ready) found.push(button('start', START_SERVER))
    return found
  }

  const buttons = job ? [{ ...button('cancel', CANCEL), on: String(job.startedAt) }] : idle()
  const has = (ops: readonly ProjectOp[]) => buttons.some((found) => ops.includes(found.op))
  const reason =
    group ?? (held && has(HELD_BACK) ? HAND_BACK_FIRST : !forSync && has(['sync']) ? OPEN_WORKSPACE_FIRST : null)

  const failed = job ? null : project.failure
  const invalid = !job && manifest?.kind === 'invalid'
  const first = space.workspace === null && synced === null && forSync !== null

  return {
    synced: syncedText(synced, locale, now),
    doing: doingText(project),
    buttons,
    reason: quiet ? null : reason,
    failure: failed && {
      message: failed.message,
      ...listed(failed.details),
      output: failed.output,
      outputOff: lost || !ready,
      dismiss: { ...button('dismiss', DISMISS), on: failureKey(failed)! }
    },
    mistake: invalid && !failed && manifest.kind === 'invalid' ? listed(manifest.details) : null,
    mistakenSetup: invalid
      ? { ...button('setup', project.ready ? RUN_SETUP_AGAIN : RUN_SETUP), off: true, why: group ?? MISTAKE }
      : null,
    about: first ? `${REPLACES}${agentsMaySync(forSync.name)}` : REPLACES
  }
}
