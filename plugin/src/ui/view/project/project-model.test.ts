// The project's two lines, its buttons, why they are off and what failed.

import { assert, test } from 'orca/testing'
import type { Project, Snapshot, Space } from '../../../protocol.ts'
import { humanLease, askingLease, project, space } from '../../testing/snapshots.ts'
import { projectModel, workspacesOf, type ProjectInput } from './project-model.ts'

/** 3 Jan 2027, 15:00 where the test runs. */
const NOW = new Date(2027, 0, 3, 15, 0).getTime()
const AT = new Date(2027, 0, 3, 10, 42).getTime()
const DOCS = { id: 'ws-docs', name: 'docs' }
const APP = { id: 'ws-app', name: 'app' }
const focus = (over: Partial<NonNullable<Snapshot['focused']>> = {}) => ({ ...DOCS, local: true, ...over })

const synced = (over: Partial<NonNullable<Project['synced']>> = {}) => ({ workspace: DOCS, at: AT, files: 412, bytes: 9000, ...over })
const OK = (start = true) => ({ kind: 'ok' as const, previewPort: null, start })
const job = (step: NonNullable<Project['job']>['step'], over: Partial<NonNullable<Project['job']>> = {}) => ({
  step,
  by: 'person' as const,
  startedAt: 1,
  done: null,
  total: null,
  ...over
})
const running = (url: string | null = 'http://localhost:5173') => ({ state: 'running' as const, url })

function model(over: Partial<Project> = {}, { of = {}, ...input }: Partial<ProjectInput> & { of?: Partial<Space> } = {}) {
  return projectModel({
    space: space('bot', { name: 'Build box', project: project(over), ...of }),
    focused: focus(),
    lost: false,
    ready: true,
    settling: false,
    pending: null,
    locale: 'en-GB',
    now: NOW,
    ...input
  })!
}
const labels = (found: ReturnType<typeof model>) => found.buttons.map((button) => button.label)
/** Each button as `label`, or `(label)` while it is off. */
const drawn = (found: ReturnType<typeof model>) => found.buttons.map((b) => (b.off ? `(${b.label})` : b.label))

test('a computer whose project is not known shows nothing', () => {
  const input = { space: space('bot'), focused: focus(), lost: false, ready: true, settling: false, pending: null, locale: 'en-GB', now: NOW }
  assert.equal(projectModel(input), null)
})

test('line 1 says what was copied, and on another day than today when', () => {
  assert.equal(model().synced, 'Not synced yet')
  assert.equal(model({ synced: synced() }).synced, 'Synced docs at 10:42, 412 files')
  assert.equal(model({ synced: synced({ files: 1 }) }).synced, 'Synced docs at 10:42, 1 file')
  const yesterday = new Date(2027, 0, 2, 10, 42).getTime()
  assert.equal(model({ synced: synced({ at: yesterday }) }).synced, 'Synced docs on 2 Jan, 10:42, 412 files')
  assert.equal(model({ synced: synced({ files: 0, at: new Date(2027, 0, 3, 0, 0).getTime() }) }).synced, 'Synced docs at 0:00, 0 files')
})

const LINES: [string, Partial<Project>, string | null][] = [
  ['nothing runs', {}, null],
  ['checking', { job: job('checking') }, 'Checking what changed…'],
  ['copying with numbers', { job: job('copying', { done: 120, total: 412 }) }, 'Copying 120 of 412 files…'],
  ['copying one', { job: job('copying', { done: 0, total: 1 }) }, 'Copying 0 of 1 file…'],
  ['copying without numbers', { job: job('copying') }, 'Copying files…'],
  ['setup', { job: job('setup') }, 'Running setup…'],
  ['starting', { job: job('starting') }, 'Starting the server…'],
  ['a server with an address', { server: running() }, 'Server ready at http://localhost:5173'],
  ['a server without one', { server: running(null) }, 'The server is running'],
  ['a server that ended', { server: { state: 'exited', url: null } }, 'The server stopped'],
  ['a job over a server', { job: job('checking'), server: running() }, 'Checking what changed…'],
  ['an agent’s job', { job: job('setup', { by: 'agent' }) }, 'Running setup… An agent started this.']
]
for (const [when, over, line] of LINES) {
  test(`line 2 while ${when}: ${line}`, () => assert.equal(model(over).doing, line))
}

test('with a job there is only Cancel', () => {
  const found = model({ job: job('setup'), manifest: OK(), ready: true, server: running(), synced: synced() })
  assert.deepEqual(drawn(found), ['Cancel'])
})

test('Sync names the workspace, says again for the one already there, and stands alone with none', () => {
  assert.deepEqual(labels(model()), ['Sync docs'])
  assert.deepEqual(labels(model({ synced: synced() })), ['Sync docs again'])
  assert.deepEqual(labels(model({ synced: synced({ workspace: APP }) })), ['Sync docs'])
  assert.deepEqual(labels(model({}, { focused: focus({ local: false }) })), ['Sync'])
  assert.deepEqual(labels(model({}, { focused: null })), ['Sync'])
  assert.deepEqual(labels(model({}, { of: { workspace: APP } })), ['Sync app'])
})

test('Run setup needs a manifest that is ok and a workspace, and says again once it ran', () => {
  assert.deepEqual(labels(model({ manifest: OK(), synced: synced() })), ['Sync docs again', 'Run setup'])
  assert.deepEqual(labels(model({ manifest: OK(false), synced: synced(), ready: true })), ['Sync docs again', 'Run setup again'])
  assert.deepEqual(labels(model({ manifest: OK() }, { of: { workspace: APP } })), ['Sync app', 'Run setup'])
  assert.deepEqual(labels(model({ manifest: OK() })), ['Sync docs'])
  for (const manifest of [null, { kind: 'none' as const }, { kind: 'invalid' as const, details: [] }]) {
    assert.deepEqual(labels(model({ manifest, synced: synced() })), ['Sync docs again'])
  }
})

test('Start server needs a start command, a setup that ran and no server; Stop server only a server', () => {
  const base = { synced: synced(), ready: true, manifest: OK() }
  assert.deepEqual(labels(model(base)), ['Sync docs again', 'Run setup again', 'Start server'])
  assert.deepEqual(labels(model({ ...base, server: { state: 'exited', url: null } })).at(-1), 'Start server')
  assert.deepEqual(labels(model({ ...base, ready: false })), ['Sync docs again', 'Run setup'])
  assert.deepEqual(labels(model({ ...base, manifest: OK(false) })), ['Sync docs again', 'Run setup again'])
  assert.deepEqual(labels(model({ ...base, server: running() })), ['Sync docs again', 'Run setup again', 'Stop server'])
  assert.deepEqual(labels(model({ server: running() })), ['Sync docs', 'Stop server'])
})

test('each op is sent with its own workspace', () => {
  const ids = (found: ReturnType<typeof model>) => found.buttons.map((b) => [b.op, b.workspaceId])
  const all = { synced: synced({ workspace: APP }), manifest: OK(), ready: true }
  assert.deepEqual(ids(model(all)), [['sync', 'ws-docs'], ['setup', 'ws-app'], ['start', null]])
  const own = { of: { workspace: { id: 'ws-own', name: 'own' } } }
  assert.deepEqual(ids(model(all, own)), [['sync', 'ws-own'], ['setup', 'ws-own'], ['start', null]])
  assert.deepEqual(ids(model({ server: running() })), [['sync', 'ws-docs'], ['stop', null]])
  assert.deepEqual(ids(model({ job: job('setup') })), [['cancel', null]])
  assert.deepEqual(model({ failure: { code: 'sync_failed', message: 'No.', details: [], output: false } }).failure!.dismiss.workspaceId, null)
})

test('the workspaces: its own first, else the local one in focus for a sync and the one synced for a setup', () => {
  const held = project({ synced: synced({ workspace: APP }) })
  const own = { id: 'ws-own', name: 'own' }
  assert.deepEqual(workspacesOf(space('bot', { workspace: own, project: held }), focus()), { forSync: own, forSetup: own })
  assert.deepEqual(workspacesOf(space('bot', { project: held }), focus()), { forSync: DOCS, forSetup: APP })
  assert.deepEqual(workspacesOf(space('bot', { project: project() }), focus({ local: false })), { forSync: null, forSetup: null })
})

const EVERYTHING: Partial<Project> = {
  synced: synced(),
  manifest: OK(),
  ready: true,
  server: running(),
  failure: { code: 'setup_failed', message: 'Setup failed.', details: [], output: true }
}
const OFF = ['(Sync docs again)', '(Run setup again)', '(Stop server)']

test('off with one reason for all, the first that holds', () => {
  const stopped = { of: { status: { kind: 'stopped' as const }, lease: humanLease() }, focused: null }
  const cases: [Partial<Parameters<typeof model>[1]>, string | null][] = [
    [{ lost: true, ready: false, ...stopped }, 'Lost contact'],
    [{ ready: false, ...stopped }, "pasokon isn't ready"],
    [{ ...stopped }, 'Start this computer first']
  ]
  for (const [input, reason] of cases) {
    const found = model(EVERYTHING, { ...input, focused: focus() })
    assert.deepEqual([found.reason, drawn(found), found.failure!.dismiss.off], [reason, OFF, true], String(reason))
  }
})

test('while the person is in control: Hand back first, and Stop server, Cancel and Dismiss stay on', () => {
  const held = { of: { lease: humanLease() } }
  const found = model(EVERYTHING, held)
  assert.deepEqual([found.reason, drawn(found), found.failure!.dismiss.off], ['Hand back first', ['(Sync docs again)', '(Run setup again)', 'Stop server'], false])
  const busy = model({ job: job('copying') }, held)
  assert.deepEqual([busy.reason, drawn(busy)], [null, ['Cancel']])
  assert.deepEqual(model(EVERYTHING, { of: { lease: askingLease() } }).reason, null)
})

test('Open a workspace on this Mac first is for Sync alone, and comes last', () => {
  const found = model({ synced: synced(), manifest: OK() }, { focused: null })
  assert.deepEqual([found.reason, drawn(found)], ['Open a workspace on this Mac first', ['(Sync)', 'Run setup']])
  assert.equal(model({}, { focused: null, of: { lease: humanLease() } }).reason, 'Hand back first')
  assert.equal(model({ job: job('checking') }, { focused: null }).reason, null)
})

test('while pasokon has only just stopped being ready, all are off with no reason', () => {
  const found = model(EVERYTHING, { ready: false, settling: true })
  assert.deepEqual([found.reason, drawn(found), found.failure!.dismiss.off], [null, OFF, true])
  assert.equal(model(EVERYTHING, { ready: false, settling: true, lost: true }).reason, 'Lost contact')
})

const PENDING = [
  ['sync', { synced: synced() }, 'Syncing…'],
  ['setup', { synced: synced(), manifest: OK() }, 'Starting setup…'],
  ['start', { synced: synced(), manifest: OK(), ready: true }, 'Starting…'],
  ['stop', { server: running() }, 'Stopping…'],
  ['cancel', { job: job('setup') }, 'Cancelling…']
] as const
for (const [op, over, words] of PENDING) {
  test(`while ${op} is pending its button reads ${words}, and the whole group is off`, () => {
    const found = model(over, { pending: op })
    assert.equal(found.buttons.find((b) => b.op === op)!.label, words)
    assert.ok(found.buttons.every((b) => b.off))
    assert.equal(found.reason, null)
  })
}

test('a pending dismiss keeps its word and turns the group off', () => {
  const found = model(EVERYTHING, { pending: 'dismiss' })
  assert.deepEqual([found.failure!.dismiss.label, found.failure!.dismiss.off, found.buttons.every((b) => b.off)], ['Dismiss', true, true])
})

test('Sync asks only before another workspace takes the place of the one there', () => {
  const asked = (found: ReturnType<typeof model>) => found.buttons.find((b) => b.op === 'sync')?.question ?? null
  assert.equal(asked(model()), null)
  assert.equal(asked(model({ synced: synced() })), null)
  assert.equal(asked(model({ synced: synced({ workspace: APP }) }, { focused: null })), null)
  assert.deepEqual(asked(model({ synced: synced({ workspace: APP }) })), {
    question: 'Replace app with docs on Build box? Everything in /workspace there is removed.',
    yes: 'Replace'
  })
})

const failure = (details: string[], output = false) => ({ code: 'setup_failed' as const, message: 'Setup failed.', details, output })
const seven = ['one', 'two', 'three', 'four', 'five', 'six', 'seven']

test('a failure: its message, five details and how many more, Show output and Dismiss', () => {
  const found = model({ failure: failure(seven, true) }).failure!
  assert.deepEqual([found.message, found.details, found.more, found.output], ['Setup failed.', seven.slice(0, 5), 'and 2 more', true])
  assert.deepEqual([found.dismiss.label, found.dismiss.op, found.dismiss.off], ['Dismiss', 'dismiss', false])
  const short = model({ failure: failure(seven.slice(0, 5)) }).failure!
  assert.deepEqual([short.more, short.output], [null, false])
  assert.equal(model({ failure: failure([]), job: job('checking') }).failure, null)
})

test('a manifest with a mistake stands where Run setup would, unless a failure or a job is there', () => {
  const invalid = { kind: 'invalid' as const, details: seven }
  const found = model({ manifest: invalid, synced: synced() })
  assert.deepEqual([found.mistake, found.mistakenSetup?.off], [{ details: seven.slice(0, 5), more: 'and 2 more' }, true])
  assert.deepEqual(drawn(found), ['Sync docs again'])
  const failed = model({ manifest: invalid, failure: failure([]) })
  assert.deepEqual([failed.mistake, failed.mistakenSetup?.label], [null, 'Run setup'])
  const busy = model({ manifest: invalid, job: job('checking') })
  assert.deepEqual([busy.mistake, busy.mistakenSetup], [null, null])
  assert.equal(model({ manifest: OK() }).mistake, null)
})

test('the text under the section, and what a standalone computer’s first sync allows', () => {
  const about = 'Replaces the copied files in /workspace, also ones changed on this computer. Secret files such as .env are left out.'
  const allows = `${about} Agents on this computer can then sync docs again by themselves.`
  assert.equal(model().about, allows)
  assert.equal(model({ synced: synced() }).about, about)
  assert.equal(model({}, { of: { workspace: APP } }).about, about)
  assert.equal(model({}, { focused: null }).about, about)
})

test('each button that is off says why on its own', () => {
  const held = model({ server: running(), synced: synced() }, { of: { lease: humanLease() } })
  assert.deepEqual(held.buttons.map((b) => [b.op, b.why]), [['sync', 'Hand back first'], ['stop', null]])
  assert.equal(model({}, { focused: null }).buttons[0]!.why, 'Open a workspace on this Mac first')
  assert.equal(model({}, { lost: true, focused: null }).buttons[0]!.why, 'Lost contact')
  assert.equal(model({}, { pending: 'sync' }).buttons[0]!.why, null)
  // Run setup under a mistake says so, unless something comes before it.
  const invalid = { manifest: { kind: 'invalid' as const, details: [] } }
  assert.deepEqual([model(invalid).mistakenSetup!.why, model({ ...invalid, ready: true }).mistakenSetup!.label], ['.pasokon.json has a mistake', 'Run setup again'])
  assert.equal(model(invalid, { ready: false }).mistakenSetup!.why, "pasokon isn't ready")
  assert.equal(model(invalid, { of: { lease: humanLease() } }).mistakenSetup!.why, '.pasokon.json has a mistake')
})

