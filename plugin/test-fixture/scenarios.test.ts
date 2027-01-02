import { assert, test } from 'orca/testing'
import type { Lease, SpaceStatus } from '../src/protocol.ts'
import { SCENARIOS } from './scenarios.ts'

const all = Object.values(SCENARIOS)
const spaces = all.flatMap((s) => s.spaces)

test('every SpaceStatus and Lease shape has a scenario', () => {
  const statuses: Record<SpaceStatus['kind'], true> = { running: true, suspended: true, stopped: true, busy: true, failed: true }
  for (const kind of Object.keys(statuses)) assert.ok(spaces.some((s) => s.status.kind === kind), kind)
  assert.deepEqual([...new Set(spaces.flatMap((s) => (s.status.kind === 'suspended' ? [s.status.why] : [])))].sort(), ['idle', 'person'])

  const shape = (lease: Lease) =>
    lease.owner === 'agent'
      ? `agent ${lease.agent ? 'active' : 'none'}`
      : lease.owner === 'human'
        ? `human ${lease.request ? (lease.request.waiting ? 'asked' : 'timed out') : 'alone'}`
        : 'asks'
  assert.deepEqual([...new Set(spaces.map((s) => shape(s.lease)))].sort(), [
    'agent active',
    'agent none',
    'asks',
    'human alone',
    'human asked',
    'human timed out'
  ])
})

test('running counts match the Spaces and never pass the limit', () => {
  for (const [name, s] of Object.entries(SCENARIOS)) {
    const running = s.spaces.filter((x) => x.status.kind === 'running' || x.status.kind === 'busy').length
    assert.equal(s.running.count, running, name)
    assert.ok(running <= s.running.max, name)
  }
  assert.equal(SCENARIOS['limit-reached'].running.count, SCENARIOS['limit-reached'].running.max)
})

test('the shot states hold what their names say', () => {
  assert.equal(SCENARIOS['blocked-setup'].health.state, 'blocked')
  assert.equal(SCENARIOS.empty.spaces.length, 0)
  assert.equal(SCENARIOS.orphans.orphans.length, 2)
  assert.ok(SCENARIOS['removed-workspace'].spaces.some((s) => s.removedWorkspace !== null))
  assert.ok(!SCENARIOS['unknown-space'].spaces.some((s) => s.id === 'app'))
})

test('no scenario has saved credentials yet', () => {
  for (const [name, scenario] of Object.entries(SCENARIOS)) assert.equal(scenario.vault, null, name)
})
