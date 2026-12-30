import { assert, test } from 'orca/testing'
import type { HealthCheck, Snapshot, Space } from '../../../protocol.ts'
import { agentLease, askingLease, humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { LOST } from '../../view/words.ts'
import { shownModel } from './shown-space-model.ts'

const app = { id: 'ws-app', name: 'app', local: true }

const check = (status: HealthCheck['status'], title: string, detail = ''): HealthCheck => ({
  id: 'docker',
  title,
  status,
  detail,
  fix: null,
  progress: null
})

const nothing = (over: Partial<Snapshot>) => shownModel({ snapshot: snapshot(1, over), lost: false, space: null })
const text = (model: ReturnType<typeof shownModel>) => (model.kind === 'text' ? model.text : `space ${model.name}`)

test('a shown Space has its name, and its backend and status under it', () => {
  const remote = space('app', { name: 'App', backend: 'remote', status: { kind: 'stopped' } })
  assert.deepEqual(shownModel({ snapshot: snapshot(1, { spaces: [remote] }), lost: false, space: remote }), {
    kind: 'space',
    name: 'App',
    meta: 'Remote · Off'
  })
})

test('before the first Snapshot it is loading, or says contact is lost', () => {
  assert.equal(text(shownModel({ snapshot: null, lost: false, space: null })), 'Loading…')
  assert.equal(text(shownModel({ snapshot: null, lost: true, space: null })), LOST)
})

test('lost contact with a Snapshot keeps what was there', () => {
  const found = space('app')
  assert.equal(text(shownModel({ snapshot: snapshot(1, { spaces: [found] }), lost: true, space: found })), 'space app')
})

test('with none chosen it says why, by the focused workspace', () => {
  assert.equal(text(nothing({ focused: app })), 'app has no computer yet.')
  assert.equal(text(nothing({ focused: { ...app, local: false } })), 'Computers work only with workspaces on this Mac.')
  assert.equal(text(nothing({ focused: null })), 'Open a workspace, or make a standalone computer.')
})

test('while health is not ok the Space is hidden, with the first failed check', () => {
  const found = space('app')
  const checks = [
    check('ok', 'Orca'),
    check('optional_missing', 'Lume', 'Only for macOS.'),
    check('failed', 'Docker', 'Docker is not running.'),
    check('failed', 'Image', 'No image.')
  ]
  const blocked = snapshot(1, { spaces: [found], health: { state: 'blocked', checks } })
  assert.deepEqual(shownModel({ snapshot: blocked, lost: false, space: found }), {
    kind: 'text',
    text: "pasokon isn't ready yet",
    check: { title: 'Docker', detail: 'Docker is not running.' },
    holding: null
  })
})

test('while health is being checked it says so', () => {
  const model = nothing({ focused: app, health: { state: 'checking', checks: [check('checking', 'Docker')] } })
  assert.deepEqual(model, { kind: 'text', text: 'Checking…', check: null, holding: null })
})

test("while health is not ok, a Space that is not the agent's keeps its name, to be handed back", () => {
  const holding = (lease: Space['lease']) => {
    const found = space('app', { name: 'App', lease })
    const blocked = snapshot(1, { spaces: [found], health: { state: 'blocked', checks: [] } })
    const model = shownModel({ snapshot: blocked, lost: false, space: found })
    return model.kind === 'text' ? model.holding : 'the whole Space'
  }
  assert.equal(holding(humanLease()), 'App')
  assert.equal(holding(askingLease()), 'App')
  assert.equal(holding(agentLease()), null)
})

test('with none chosen, lost contact says so in place of why there is none', () => {
  const stale = snapshot(1, { focused: app })
  assert.equal(text(shownModel({ snapshot: stale, lost: true, space: null })), LOST)
})

test('not ready and without contact says that contact is lost, and keeps the held Space', () => {
  const found = space('app', { name: 'App', lease: humanLease() })
  const checks = [check('failed', 'Docker', 'Docker is not running.')]
  const blocked = snapshot(1, { spaces: [found], health: { state: 'blocked', checks } })
  assert.deepEqual(shownModel({ snapshot: blocked, lost: true, space: found }), {
    kind: 'text',
    text: LOST,
    check: null,
    holding: 'App'
  })
})
