// Stands in for the project side: the three `project.` requests, jobs that move a step at a time, and
// what Take Control, stop, restart and delete do to them. Nothing is copied and nothing runs.

import type { ErrorCode, Project, Result, Space } from '../../src/protocol.ts'
import { done, errorText, fail } from '../../src/ui/core/result.ts'
import type { Answer } from './requests.ts'
import { unknown, type State, type Time } from './state.ts'

type Trouble = { code: ErrorCode; message: string; details?: string[]; output?: string[] }

export type ProjectAct =
  /** These fields are laid over the computer's project. */
  | { do: 'project'; spaceId: string; project: Partial<Project> }
  /** How the next job goes: this long a step, and with `trouble` it fails. */
  | { do: 'job'; stepMs: number; trouble?: Trouble }

type Job = NonNullable<Project['job']>
type Op = 'sync' | 'setup' | 'start'
type Workspace = { id: string; name: string }

const OPS = ['sync', 'setup', 'start', 'stop', 'cancel', 'dismiss']
const STEP_MS = 50
const FILES = 412
const SERVER = 'http://localhost:5173'
const OUTPUT = ['$ npm run setup', 'npm ERR! missing script: setup']
/** pasokon's service has it, so no computer may open it. */
const BLOCKED_PORT = 6768
const EMPTY: Project = { synced: null, manifest: null, job: null, ready: false, server: null, failure: null, port: null }

type Kept = {
  next: { stepMs: number; trouble?: Trouble } | null
  /** What ends the steps of each computer's job. */
  running: Map<string, () => void>
  output: Map<string, string[]>
  /** Jobs so far, so each has its own `startedAt`. */
  started: number
}

const all = new WeakMap<State, Kept>()

function keptFor(state: State): Kept {
  let kept = all.get(state)
  if (!kept) all.set(state, (kept = { next: null, running: new Map(), output: new Map(), started: 0 }))
  return kept
}

const no = (code: ErrorCode) => fail(code, errorText(code))
const copying = (count: number): Omit<Job, 'by' | 'startedAt'> => ({ step: 'copying', done: count, total: FILES })
const step = (name: Job['step']): Omit<Job, 'by' | 'startedAt'> => ({ step: name, done: null, total: null })

function stepsOf(op: Op, manifest: Project['manifest']) {
  if (op === 'start') return [step('starting')]
  const copy = [step('checking'), copying(0), copying(206)]
  if (op === 'sync') return copy
  const starts = manifest?.kind !== 'ok' || manifest.start
  return [...copy, step('setup'), ...(starts ? [step('starting')] : [])]
}

/** What the job leaves behind, having got to its end. */
function finish(kept: Kept, space: Space, op: Op, workspace: Workspace | null, now: number, trouble?: Trouble): void {
  const project = space.project!
  project.job = null
  // A failed setup or server had its files copied first.
  const copied = !trouble || (op === 'setup' && (trouble.code === 'setup_failed' || trouble.code === 'server_failed'))
  if (workspace && copied) {
    project.synced = { workspace, at: now, files: FILES, bytes: 4_200_000 }
    project.manifest ??= { kind: 'ok', previewPort: 5173, start: true }
    project.ready = false
    project.server = null
  }
  if (trouble) {
    const { code, message, details = [], output = [] } = trouble
    project.failure = { code, message, details, output: output.length > 0 }
    kept.output.set(space.id, output)
    if (code === 'server_failed') project.server = { state: 'exited', url: null }
    return
  }
  if (op === 'sync') return
  if (op === 'setup') project.ready = true
  if (project.manifest?.kind === 'ok' && project.manifest.start) project.server = { state: 'running', url: SERVER }
}

function run(state: State, time: Time, space: Space, op: Op, workspace: Workspace | null): void {
  const kept = keptFor(state)
  const { stepMs, trouble } = kept.next ?? { stepMs: STEP_MS }
  kept.next = null
  const project = space.project!
  project.failure = null
  kept.output.delete(space.id)
  const startedAt = time.now() + ++kept.started
  const steps = stepsOf(op, project.manifest)
  let at = 0
  function tick(): void {
    // Another scenario, or the computer has been removed.
    if (state.find(space.id) !== space) return
    const next = steps[at++]
    if (next) {
      project.job = { ...next, by: 'person', startedAt }
      kept.running.set(space.id, time.setTimer(tick, stepMs))
    } else finish(kept, space, op, workspace, time.now(), trouble)
    state.publish()
  }
  tick()
}

/** Ends the job where it is, and says whether there was one. */
function halt(state: State, space: Space): boolean {
  if (!space.project?.job) return false
  const kept = keptFor(state)
  kept.running.get(space.id)?.()
  kept.running.delete(space.id)
  space.project.job = null
  return true
}

/** The workspace this id names, or why it cannot be copied. */
function workspaceOf(state: State, space: Space, id: string): Workspace | 'invalid_input' | 'no_local_workspace' {
  // A computer that belongs to a workspace copies that one only.
  if (space.workspace && space.workspace.id !== id) return 'invalid_input'
  if (space.workspace) return space.workspace
  const { focused } = state.snapshot
  if (focused?.local && focused.id === id) return { id, name: focused.name }
  const synced = space.project?.synced?.workspace
  return synced?.id === id ? synced : 'no_local_workspace'
}

export function registerProject(answer: Answer, state: State, time: Time): void {
  answer('project.run', ({ spaceId, op, workspaceId, pageKey }): Result => {
    const needsWorkspace = op === 'sync' || op === 'setup'
    const fits = needsWorkspace ? Boolean(workspaceId) : workspaceId === null
    if (!spaceId || !OPS.includes(op) || !fits || !pageKey) return no('invalid_input')
    const space = state.find(spaceId)
    if (!space) return unknown()
    const project = space.project
    if (!project) return no('not_supported')
    if (op === 'dismiss') project.failure = null
    else if (op === 'cancel') halt(state, space)
    else if (op === 'stop') project.server = null
    else {
      if (space.lease.owner === 'human') return no('human_in_control')
      if (project.job) return no('space_busy')
      const workspace = workspaceId === null ? null : workspaceOf(state, space, workspaceId)
      if (typeof workspace === 'string') return no(workspace)
      run(state, time, space, op, workspace)
      return done(null)
    }
    state.publish()
    return done(null)
  })

  answer('project.output', ({ spaceId }) => {
    const space = state.find(spaceId)
    if (!space) return unknown()
    const lines = space.project?.failure?.output ? (keptFor(state).output.get(spaceId) ?? OUTPUT) : []
    return done({ lines, truncated: false })
  })

  answer('project.port', ({ spaceId, port, pageKey }): Result => {
    const inRange = port === null || (Number.isInteger(port) && port >= 1024 && port <= 49151)
    if (!spaceId || !inRange || !pageKey) return no('invalid_input')
    const space = state.find(spaceId)
    if (!space) return unknown()
    if (space.backend !== 'docker' || !space.project) return no('not_supported')
    if (port === BLOCKED_PORT) return no('port_blocked')
    space.project.port = port
    state.publish()
    return done(null)
  })
}

export function projectAct(state: State, act: ProjectAct): Result {
  if (act.do === 'job') {
    keptFor(state).next = { stepMs: act.stepMs, trouble: act.trouble }
    return done(null)
  }
  const space = state.find(act.spaceId)
  if (!space) return unknown()
  Object.assign((space.project ??= { ...EMPTY }), act.project)
  state.publish()
  return done(null)
}

/** Take Control cancels a running job. */
export function projectTaken(state: State, space: Space): void {
  if (!halt(state, space)) return
  space.project!.failure = { code: 'human_in_control', message: errorText('human_in_control'), details: [], output: false }
}

/** Stop, restart and delete turn the port off. */
export function projectPortOff(space: Space): void {
  if (space.project) space.project.port = null
}

/** Another scenario takes over: no job goes on, and nothing is planned. */
export function projectReset(state: State): void {
  for (const end of keptFor(state).running.values()) end()
  all.delete(state)
}
