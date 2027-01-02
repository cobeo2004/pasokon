import { assert, test } from 'orca/testing'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import { realDeps, type Deps, type Files } from '../deps.ts'
import type { SidecarState } from '../state/health.ts'
import { createFakeSpawner, type FakeSpawner } from '../testing/fake-spawn.ts'
import { STOP_TIMEOUT_MS } from './process.ts'
import { createSupervisor, type Connection, type Supervisor } from './supervisor.ts'

const FIRST = '/first/bin/pasokon'
const SECOND = '/second/bin/pasokon'

function setup(options: { ignoreStop?: boolean } = {}) {
  const clock = fakeClock(1000)
  let spawner!: FakeSpawner
  spawner = createFakeSpawner({
    ready: () => ({ port: 4000 + spawner.children.length, token: `token-${spawner.children.length}` }),
    closeOnStdinEnd: !options.ignoreStop
  })
  const executable = new Set([FIRST])
  const identities = new Map<string, string | null>([
    [FIRST, 'dev:1:100:1000'],
    [SECOND, 'dev:2:200:2000']
  ])
  const files: Files = {
    ...realDeps().files,
    isExecutableFile: (path) => executable.has(path),
    identity: (path) => identities.get(path) ?? null
  }
  const deps: Deps = {
    ...realDeps(),
    clock,
    spawn: spawner.spawn,
    files,
    env: { PATH: '/first/bin:/second/bin', HOME: '/home/test' }
  }
  const sidecars: SidecarState[] = []
  const ready: Connection[] = []
  const events: string[] = []
  let lost = 0
  let supervisor!: Supervisor
  supervisor = createSupervisor({
    deps,
    getSettings: () => ({
      idleSuspendMinutes: 30,
      mcpMode: 'codemode',
      syncMaxMegabytes: 100,
      syncMaxFiles: 5000
    }),
    log: () => {},
    onSidecar: (state) => {
      events.push(`sidecar:${state.kind}`)
      sidecars.push(state)
    },
    onReady: (connection) => ready.push(connection),
    onLost: () => {
      lost += 1
      events.push(`lost:${supervisor.connection() === null}:${supervisor.sidecar().kind}`)
    }
  })
  const settle = () => clock.advance(0)
  return {
    clock,
    spawner,
    supervisor,
    sidecars,
    ready,
    events,
    settle,
    lost: () => lost,
    setExecutable(path: string, present: boolean) {
      if (present) executable.add(path)
      else executable.delete(path)
    },
    setIdentity(path: string, identity: string | null) {
      identities.set(path, identity)
    }
  }
}

test('updated needs ready and a non-null identity, then sees another path or identity', async () => {
  const h = setup()
  assert.equal(h.supervisor.updated(), false, 'not started')
  h.supervisor.start()
  await h.settle()
  assert.equal(h.supervisor.updated(), false)

  h.setIdentity(FIRST, 'dev:1:200:2000')
  assert.equal(h.supervisor.updated(), true)
  h.setIdentity(FIRST, null)
  assert.equal(h.supervisor.updated(), false)
  h.setIdentity(FIRST, 'dev:1:100:1000')
  assert.equal(h.supervisor.updated(), false)

  h.setExecutable(FIRST, false)
  assert.equal(h.supervisor.updated(), false)
  h.setExecutable(SECOND, true)
  assert.equal(h.supervisor.updated(), true)
  h.setIdentity(SECOND, null)
  assert.equal(h.supervisor.updated(), false)
  h.setIdentity(SECOND, 'dev:2:200:2000')
  assert.equal(h.supervisor.updated(), true)
  h.setExecutable(SECOND, false)
  assert.equal(h.supervisor.updated(), false)
})

test('restart drops the connection first, tells the app, waits for the old child, and shares one promise', async () => {
  const h = setup({ ignoreStop: true })
  h.supervisor.start()
  await h.settle()
  const old = h.spawner.children[0]!.child
  h.events.length = 0

  const first = h.supervisor.restart()
  const second = h.supervisor.restart()
  assert.equal(first, second)
  assert.equal(h.supervisor.connection(), null)
  assert.deepEqual(h.events, ['lost:true:ok', 'sidecar:checking'])
  assert.equal(h.lost(), 1)
  assert.equal(old.stdinClosed, true)
  await h.settle()
  assert.equal(h.spawner.children.length, 1, 'no attempt before the old child ends')

  old.close(0)
  await h.settle()
  await first
  assert.equal(h.spawner.children.length, 2)
  assert.equal(h.supervisor.connection()?.run, 2)
  assert.equal(h.supervisor.sidecar().kind, 'ok')
  assert.equal(h.sidecars.some((state) => state.kind === 'failed'), false)
})

test('recheck during a restart waits for the new attempt outcome and starts nothing early', async () => {
  const h = setup({ ignoreStop: true })
  h.supervisor.start()
  await h.settle()
  const old = h.spawner.children[0]!.child
  const restart = h.supervisor.restart()
  let checked = false
  const waiting = h.supervisor.recheck().then(() => {
    checked = true
  })
  await h.settle()
  assert.equal(checked, false)
  assert.equal(h.spawner.children.length, 1)
  old.close(0)
  await h.settle()
  await waiting
  assert.equal(checked, true)
  assert.equal(h.spawner.children.length, 2)
  await restart
  assert.equal(h.supervisor.connection()?.run, 2)
})

test('stop during a restart waits for the old child and never starts another attempt', async () => {
  const h = setup({ ignoreStop: true })
  h.supervisor.start()
  await h.settle()
  const old = h.spawner.children[0]!.child
  const restart = h.supervisor.restart()
  let stopped = false
  const stopping = h.supervisor.stop().then(() => {
    stopped = true
  })
  await h.settle()
  assert.equal(stopped, false)
  assert.equal(h.spawner.children.length, 1)
  old.close(0)
  await stopping
  await restart
  await h.settle()
  assert.equal(h.spawner.children.length, 1)
  assert.equal(h.supervisor.connection(), null)
  await h.clock.advance(1_000_000)
  assert.equal(h.spawner.children.length, 1)
})

test('an old child that ignores stop gets a new attempt only after the stop limit', async () => {
  const h = setup({ ignoreStop: true })
  h.supervisor.start()
  await h.settle()
  const old = h.spawner.children[0]!.child
  const restart = h.supervisor.restart()
  await h.settle()
  assert.equal(h.spawner.children.length, 1)
  assert.equal(old.stdinClosed, true)
  await h.clock.advance(STOP_TIMEOUT_MS - 1)
  assert.equal(h.spawner.children.length, 1)
  await h.clock.advance(1)
  await h.settle()
  assert.equal(h.spawner.children.length, 2)
  await restart
  assert.equal(h.supervisor.connection()?.run, 2)
})

test('restart does nothing when the sidecar is not ready', async () => {
  const h = setup()
  h.setExecutable(FIRST, false)
  h.supervisor.start()
  await h.settle()
  assert.equal(h.supervisor.sidecar().kind, 'missing')
  await h.supervisor.restart()
  assert.equal(h.spawner.children.length, 0)
})
