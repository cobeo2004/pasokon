// The Snapshots of a computer with a project, one for each state its section and menu draw. The
// computer is `app` in all of them, so the tab's file names it.

import type { Project, Space } from '../src/protocol.ts'
import { NOW, snapshot, space } from './scenarios.ts'
import { REMOTE_CAN } from './sidebar-scenarios.ts'

const MINUTE = 60_000
const APP = { id: 'ws-app', name: 'app' }
const DOCS = { id: 'ws-docs', name: 'docs' }
const OK = { kind: 'ok' as const, previewPort: 5173, start: true }
const RUNNING = { state: 'running' as const, url: 'http://localhost:5173' }

const project = (over: Partial<Project> = {}): Project => ({
  synced: null,
  manifest: null,
  job: null,
  ready: false,
  server: null,
  failure: null,
  port: null,
  ...over
})
const synced = (workspace = APP) => ({ workspace, at: NOW - 18 * MINUTE, files: 412, bytes: 4_200_000 })
const job = (step: NonNullable<Project['job']>['step'], over: Partial<NonNullable<Project['job']>> = {}) => ({
  step,
  by: 'person' as const,
  startedAt: NOW - MINUTE,
  done: null,
  total: null,
  ...over
})
/** One computer, `app`, with this project. */
const one = (over: Partial<Project>, extra: Partial<Space> = {}) => snapshot([space({ ...extra, project: project(over) })])
/** What is there once a sync has been made. */
const copied = { synced: synced(), manifest: OK }

const DETAILS = [
  'Command 2 of 3: npm run db:migrate',
  'Exit status 1',
  'Ran for 48 seconds',
  'Working folder: /workspace',
  'Node 22.12.0',
  'npm 10.9.0',
  'The last lines are in the output'
]
const FAILED = { code: 'setup_failed' as const, message: 'The project setup failed.', details: DETAILS, output: true }

const LONG = 'a-name-with-no-place-to-break-it-anywhere-0123456789012345678901234567890123456789'
const markup = snapshot(
  [
    space({
      name: `<b>Build box</b> ${LONG}`,
      workspace: null,
      project: project({
        synced: synced({ id: 'ws-old', name: `<i>old</i>-${LONG}` }),
        manifest: OK,
        ready: true,
        server: { state: 'running', url: `<a href="https://example.invalid/">http://localhost:5173/${LONG}</a>` },
        failure: {
          code: 'setup_failed',
          message: '<img src=x onerror="window.injected=true">',
          details: ['<script>window.injected=true</script>', `<u>preview.port</u> ${LONG}`],
          output: true
        }
      })
    })
  ],
  { focused: { id: 'ws-x', name: `<u>docs</u>-${LONG}`, local: true } }
)

export const PROJECT_SCENARIOS = {
  'project-new': one({}),
  'project-synced': one(copied),
  'project-copying': one({ ...copied, job: job('copying', { done: 120, total: 412 }) }),
  'project-setup-running': one({ ...copied, job: job('setup') }),
  'project-ready': one({ ...copied, ready: true, server: RUNNING }),
  'project-server-exited': one({ ...copied, ready: true, server: { state: 'exited', url: null } }),
  'project-failed': one({ ...copied, failure: FAILED }),
  'project-invalid': one({
    synced: synced(),
    manifest: { kind: 'invalid', details: ['preview.port: 80 is not from 1024 to 49151', 'start: the command is empty'] }
  }),
  /** A computer of no workspace with `app` on it, while `docs` is in focus. */
  'project-other-workspace': snapshot([space({ name: 'Build box', workspace: null, project: project(copied) })], {
    focused: { ...DOCS, local: true }
  }),
  'project-in-control': one(
    { ...copied, ready: true, server: RUNNING },
    { lease: { owner: 'human', epoch: 3, since: NOW - MINUTE, request: null } }
  ),
  'project-port-on': one({ ...copied, ready: true, server: RUNNING, port: 5173 }),
  'project-remote': one(copied, { name: 'Build box', backend: 'remote', can: REMOTE_CAN, workspace: null }),
  /** Names, details and the address written as markup, and long: all of it shows as text. */
  'project-markup': markup
}
