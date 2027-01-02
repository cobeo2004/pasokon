import { assert, test } from 'orca/testing'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import { realDeps, type Deps, type Files } from '../deps.ts'
import type { SidecarState } from '../state/health.ts'
import { createFakeSpawner, type FakeBehavior, type FakeSpawner } from '../testing/fake-spawn.ts'
import {
  createSupervisor,
  READY_RESET_MS,
  MISSING_RETRY_MS,
  type Connection,
  type Supervisor
} from './supervisor.ts'

function setup(options: { behavior?: FakeBehavior; present?: boolean; clockStart?: number } = {}) {
  const clock = fakeClock(options.clockStart ?? 1000)
  let present = options.present ?? true
  let spawner: FakeSpawner
  spawner = createFakeSpawner({
    behavior: options.behavior ?? { kind: 'ready' },
    ready: () => ({
      port: 4000 + spawner.children.length,
      token: `token-${spawner.children.length}`
    })
  })
  const files: Files = {
    ...realDeps().files,
    isExecutableFile: (path) => present && path === '/fake/bin/pasokon'
  }
  const deps: Deps = {
    ...realDeps(),
    clock,
    spawn: spawner.spawn,
    files,
    env: { PATH: '/fake/bin', HOME: '/home/test' }
  }
  const sidecars: SidecarState[] = []
  const ready: Connection[] = []
  let lost = 0
  const lines: string[] = []
  const supervisor: Supervisor = createSupervisor({
    deps,
    getSettings: () => ({
      idleSuspendMinutes: 30,
      mcpMode: 'codemode',
      syncMaxMegabytes: 100,
      syncMaxFiles: 5000
    }),
    log: (line) => lines.push(line),
    onSidecar: (state) => sidecars.push(state),
    onReady: (connection) => ready.push(connection),
    onLost: () => (lost += 1)
  })
  const settle = () => clock.advance(0)
  return {
    clock,
    spawner,
    supervisor,
    sidecars,
    ready,
    lines,
    setPresent(value: boolean) {
      present = value
    },
    lost: () => lost,
    settle
  }
}

test('a dead daemon comes back after 1 s with a new token and port, and reports lost', async () => {
  const h = setup()
  h.supervisor.start()
  await h.settle()
  const first = h.supervisor.connection()
  assert.ok(first)
  assert.equal(first.run, 1)
  assert.equal(h.supervisor.sidecar().kind, 'ok')
  assert.equal(h.ready.length, 1)

  h.spawner.children[0]!.child.close(1)
  assert.equal(h.supervisor.connection(), null)
  assert.equal(h.lost(), 1)
  assert.deepEqual(h.supervisor.sidecar(), {
    kind: 'failed',
    detail: 'The pasokon service stopped.'
  })
  await h.clock.advance(999)
  assert.equal(h.spawner.children.length, 1)
  await h.clock.advance(1)
  await h.settle()
  const second = h.supervisor.connection()
  assert.ok(second)
  assert.equal(second.run, 2)
  assert.notEqual(second.token, first.token)
  assert.notEqual(second.port, first.port)
  assert.equal(h.supervisor.sidecar().kind, 'ok')
})

test('failures wait 1, 2, 5, 10, 30 and 30 s, and a ready:false answer is waited out the same way', async () => {
  const h = setup({ behavior: { kind: 'readyFalse', message: 'Another pasokon service is already running.' } })
  h.supervisor.start()
  await h.settle()
  assert.equal(h.spawner.children.length, 1)
  assert.deepEqual(h.supervisor.sidecar(), {
    kind: 'failed',
    detail: 'Another pasokon service is already running.'
  })
  let expectedSpawns = 1
  for (const wait of [1_000, 2_000, 5_000, 10_000, 30_000, 30_000]) {
    await h.clock.advance(wait - 1)
    assert.equal(h.spawner.children.length, expectedSpawns, `not yet at ${wait}`)
    await h.clock.advance(1)
    await h.settle()
    expectedSpawns += 1
    assert.equal(h.spawner.children.length, expectedSpawns, `spawn after ${wait}`)
  }
  assert.equal(h.supervisor.connection(), null)
})

test('being ready for 60 s resets the wait to 1 s, and a short ready run does not', async () => {
  const h = setup()
  h.supervisor.start()
  await h.settle()
  await h.clock.advance(30_000)
  h.spawner.children[0]!.child.close(1)
  await h.clock.advance(1_000)
  await h.settle()
  assert.equal(h.spawner.children.length, 2, 'first death waits 1 s')
  await h.clock.advance(30_000)
  h.spawner.children[1]!.child.close(1)
  await h.clock.advance(1_000)
  await h.settle()
  assert.equal(h.spawner.children.length, 2, 'second death keeps the back-off')
  await h.clock.advance(1_000)
  await h.settle()
  assert.equal(h.spawner.children.length, 3, 'second death waits 2 s')

  await h.clock.advance(READY_RESET_MS)
  h.spawner.children[2]!.child.close(1)
  await h.clock.advance(1_000)
  await h.settle()
  assert.equal(h.spawner.children.length, 4, 'after 60 s ready it waits 1 s again')
})

test('a wrong version or protocol stops it and never restarts by itself; recheck tries again', async () => {
  const h = setup({ behavior: { kind: 'wrongVersion' } })
  h.supervisor.start()
  await h.settle()
  assert.equal(h.spawner.children.length, 1)
  const wrong = h.supervisor.sidecar()
  assert.equal(wrong.kind, 'wrong')
  assert.match(wrong.kind === 'wrong' ? wrong.detail : '', /0\.1\.0/)
  assert.equal(h.spawner.children[0]!.child.stdinClosed, true)
  await h.clock.advance(600_000)
  assert.equal(h.spawner.children.length, 1, 'no automatic restart')
  assert.equal(h.supervisor.connection(), null)

  h.spawner.behavior = { kind: 'ready' }
  const again = h.supervisor.recheck()
  await h.settle()
  await again
  assert.equal(h.spawner.children.length, 2)
  assert.equal(h.supervisor.sidecar().kind, 'ok')
  assert.ok(h.supervisor.connection())

  const protocol = setup({ behavior: { kind: 'wrongProtocol' } })
  protocol.supervisor.start()
  await protocol.settle()
  assert.equal(protocol.supervisor.sidecar().kind, 'wrong')
  await protocol.supervisor.stop()
})

test('a missing binary is looked for every 30 s, and recheck tries at once', async () => {
  const h = setup({ present: false })
  h.supervisor.start()
  await h.settle()
  assert.equal(h.supervisor.sidecar().kind, 'missing')
  assert.equal(h.spawner.children.length, 0)
  h.setPresent(true)
  await h.clock.advance(MISSING_RETRY_MS - 1)
  assert.equal(h.spawner.children.length, 0)
  await h.clock.advance(1)
  await h.settle()
  assert.equal(h.spawner.children.length, 1)
  assert.equal(h.supervisor.sidecar().kind, 'ok')

  const quick = setup({ present: false })
  quick.supervisor.start()
  await quick.settle()
  assert.equal(quick.spawner.children.length, 0)
  quick.setPresent(true)
  const tried = quick.supervisor.recheck()
  await quick.settle()
  await tried
  assert.equal(quick.spawner.children.length, 1)
  assert.ok(quick.supervisor.connection())
})

test('stop closes stdin, sends no signal and never restarts', async () => {
  const h = setup()
  h.supervisor.start()
  await h.settle()
  const child = h.spawner.children[0]!.child
  await h.supervisor.stop()
  assert.equal(child.stdinClosed, true)
  assert.deepEqual(h.spawner.signals(), [])
  assert.equal(h.supervisor.connection(), null)
  await h.clock.advance(1_000_000)
  assert.equal(h.spawner.children.length, 1)
})

test('a late ready line of an old run changes nothing', async () => {
  const h = setup({ behavior: { kind: 'half' } })
  h.supervisor.start()
  await h.settle()
  const old = h.spawner.children[0]!.child
  await h.clock.advance(60_000)
  await h.settle()
  assert.equal(h.supervisor.connection(), null)
  h.spawner.behavior = { kind: 'ready' }
  await h.clock.advance(1_000)
  await h.settle()
  const live = h.supervisor.connection()
  assert.ok(live)
  assert.equal(live.run, 2)
  old.close(0)
  old.emitLine({
    ready: true,
    port: 9999,
    operatorToken: 'old-token',
    version: '0.1.0',
    protocol: 1
  })
  await h.settle()
  assert.deepEqual(h.supervisor.connection(), live)
})
