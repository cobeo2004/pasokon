import { assert, test } from 'orca/testing'
import { REMOTE_CAN, SIDEBAR_SCENARIOS } from './sidebar-scenarios.ts'
import { SCENARIOS } from './scenarios.ts'

test('the sidebar scenarios count their running computers, never past the limit, under new names', () => {
  for (const [name, s] of Object.entries(SIDEBAR_SCENARIOS)) {
    // A remote computer takes no place.
    const local = s.spaces.filter((x) => x.backend !== 'remote')
    const running = local.filter((x) => x.status.kind === 'running' || x.status.kind === 'busy').length
    assert.equal(s.running.count, running, name)
    assert.ok(running <= s.running.max, name)
    assert.ok(!Object.hasOwn(SCENARIOS, name), name)
  }
})

test('they hold what their names say', () => {
  const all = SIDEBAR_SCENARIOS
  assert.ok(all.downloading.health.checks.some((c) => c.progress !== null))
  const [long] = all['long-setup'].health.checks
  assert.equal(long!.fix?.kind === 'command' && long!.fix.command.length, 200)
  assert.equal(all['long-names'].focused!.name.length, 60)
  assert.ok(all['long-names'].spaces.every((s) => s.name.length === 60))
  assert.ok(all['long-names'].orphans.every((o) => o.label.length === 60))
  assert.ok(all['markup-orphans'].orphans.some((o) => o.label.includes('<')))
  assert.ok(all['with-remote'].spaces.some((s) => s.backend === 'remote'))
  for (const name of ['with-remote', 'remote-failed'] as const) {
    for (const s of all[name].spaces.filter((x) => x.backend === 'remote')) assert.deepEqual(s.can, REMOTE_CAN, name)
  }
  assert.deepEqual(
    all['remote-failed'].spaces.map((s) => [s.name, s.status.kind === 'failed' ? s.status.message : s.status.kind]),
    all['with-remote'].spaces.map((s) => [s.name, s.name === 'Build box' ? 'The computer is not answering.' : s.status.kind])
  )
  assert.ok(all['paused-while-full'].running.count === all['paused-while-full'].running.max)
  for (const name of ['needs-fixing', 'fixing', 'long-fixes'] as const) {
    assert.equal(all[name].health.state, 'ok', name)
  }
  assert.ok(all['needs-fixing'].health.checks.filter((c) => c.status === 'failed').length === 2)
  assert.ok(all.fixing.health.checks.some((c) => c.status === 'checking' && c.progress !== null))
})
