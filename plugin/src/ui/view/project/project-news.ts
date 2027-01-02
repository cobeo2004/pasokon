// What is said of the project of the computer on show: a job that got there, and a new failure. Only
// a change seen while that computer was on show, and never how far a job has got. No DOM.

import type { Project, Space } from '../../../protocol.ts'
import { serverText, SETUP_FINISHED, syncedText } from './project-words.ts'

export type Told = { text: string; failed: boolean }

type Job = {
  startedAt: number
  /** The steps seen of it, which say what kind it is. */
  steps: Set<NonNullable<Project['job']>['step']>
  /** When `/workspace` had last been copied as it was first seen. */
  before: number | null
}

/** A Cancel this page sent. `held` is what would be said, until the answer tells whether to. */
type Cancel = { startedAt: number; accepted: boolean; held: Told | null }

const failureKey = (failure: Project['failure']) =>
  failure && JSON.stringify([failure.code, failure.message, failure.details])

export function createProjectNews() {
  /** The computer on show, once something is known of its project. */
  let on: string | null = null
  let job: Job | null = null
  let failed: string | null = null
  const cancels = new Map<string, Cancel>()

  /** What a job that ended without a failure achieved, or null if it did not get there. */
  function reached(ended: Job, project: Project, locale: string, now: number): string | null {
    // A setup goes on to start the server, so its own step is looked for first.
    if (ended.steps.has('setup')) return project.ready ? SETUP_FINISHED : null
    if (ended.steps.has('starting')) return project.server?.state === 'running' ? serverText(project.server) : null
    const copied = project.synced && project.synced.at !== ended.before
    return copied ? syncedText(project.synced, locale, now) : null
  }

  return {
    /** The computer on show as it is now, or null for none. Answers what is to be said of the change. */
    watch(space: Space | null, locale: string, now: number): Told | null {
      const project = space?.project ?? null
      const id = project ? space!.id : null
      const fresh = id !== on
      if (fresh && on !== null) {
        const cancel = cancels.get(on)
        if (cancel) cancel.held = null
      }
      on = id
      const running = project?.job ?? null
      const ended = !fresh && job && job.startedAt !== running?.startedAt ? job : null
      const failure = failureKey(project?.failure ?? null)
      // The same words once more are new after another run.
      const news = !fresh && failure !== null && (failure !== failed || ended !== null)
      failed = failure
      if (!running) job = null
      else {
        if (fresh || job?.startedAt !== running.startedAt) {
          job = { startedAt: running.startedAt, steps: new Set(), before: project!.synced?.at ?? null }
        }
        job.steps.add(running.step)
      }
      if (news) return { text: project!.failure!.message, failed: true }
      if (!ended || failure !== null) return null
      const text = reached(ended, project!, locale, now)
      if (text === null) return null
      const told = { text, failed: false }
      const cancel = cancels.get(space!.id)
      if (cancel?.startedAt !== ended.startedAt) return told
      if (!cancel.accepted) cancel.held = told
      return null
    },

    cancelSent(spaceId: string, startedAt: number): void {
      cancels.set(spaceId, { startedAt, accepted: false, held: null })
    },

    /** Answers what was held back for a Cancel that turned out to be refused. */
    cancelAnswered(spaceId: string, accepted: boolean): Told | null {
      const cancel = cancels.get(spaceId)
      if (!cancel) return null
      const { held } = cancel
      cancel.held = null
      if (accepted) cancel.accepted = true
      else cancels.delete(spaceId)
      return accepted ? null : held
    }
  }
}
