// What the stand-in does with a remote computer, and with the `connect` act.

import { afterEach, assert, test } from 'orca/testing'
import { settle } from '../src/ui/testing/fake-clock.ts'
import { REMOTE_CAN } from './sidebar-scenarios.ts'
import { start, stopWorker } from './worker/rig.ts'

afterEach(stopWorker)

const TROUBLE = 'The computer refused the token.'
const source = { kind: 'remote', url: 'https://box.example', token: 't' } as const
const create = { name: 'Box', workspaceId: null, source }

async function remote(scenario = 'remote-failed') {
  const f = await start()
  await f.w.request('fixture.set', { name: scenario })
  const all = async () => (await f.state()).spaces
  const far = async () => (await all()).find((space) => space.id === 'far')!
  const connect = (ms: number, trouble?: string) => f.w.request('fixture.act', { do: 'connect', ms, trouble })
  const run = (op: 'start' | 'restart' | 'suspend' | 'stop' | 'reset' | 'delete', spaceId = 'far') =>
    f.w.request('space.run', { spaceId, op })
  return { ...f, all, far, connect, run }
}

test('a remote computer that is made has its own abilities and is running at once', async () => {
  const f = await remote()
  const made = await f.w.request('space.create', create)
  assert.ok(made.ok)
  const box = (await f.all()).find((space) => space.id === made.value.spaceId)!
  assert.deepEqual([box.can, box.status], [REMOTE_CAN, { kind: 'running' }])
})

test('a remote computer cannot be paused, stopped, restarted or reset, and has no logs', async () => {
  const f = await remote()
  const before = structuredClone(await f.far())
  for (const op of ['suspend', 'stop', 'restart', 'reset'] as const) {
    const answer = await f.run(op)
    assert.equal(!answer.ok && answer.error.code, 'invalid_input', op)
  }
  const logs = await f.w.request('space.logs', { spaceId: 'far' })
  assert.equal(!logs.ok && logs.error.code, 'invalid_input')
  assert.deepEqual(await f.far(), before)
  assert.ok((await f.w.request('space.logs', { spaceId: 'app' })).ok)
})

test('without the act a start of a remote computer works at once', async () => {
  const f = await remote()
  assert.ok((await f.run('start')).ok)
  assert.deepEqual((await f.far()).status, { kind: 'running' })
})

test('connect: a start answers at once, is busy for that long, then runs or fails with the sentence', async () => {
  for (const trouble of [undefined, TROUBLE]) {
    const f = await remote()
    await f.connect(1500, trouble)
    assert.ok((await f.run('start')).ok)
    await f.clock.advance(1499)
    assert.deepEqual((await f.far()).status, { kind: 'busy', op: 'starting' })
    const posted = f.w.posts.length
    await f.clock.advance(1)
    assert.deepEqual((await f.far()).status, trouble ? { kind: 'failed', message: trouble } : { kind: 'running' })
    assert.ok(f.w.posts.slice(posted).some((post) => post.event === 'state.changed'))
  }
})

test('connect: a create answers after that long, and a refused one makes nothing', async () => {
  for (const trouble of [undefined, TROUBLE]) {
    const f = await remote()
    const count = (await f.all()).length
    await f.connect(1500, trouble)
    let answer: unknown
    const asked = f.w.request('space.create', create).then((value) => (answer = value))
    await f.clock.advance(1499)
    assert.equal(answer, undefined)
    assert.equal((await f.all()).length, count)
    await f.clock.advance(1)
    await asked
    if (trouble) assert.deepEqual(answer, { ok: false, error: { code: 'backend_failed', message: trouble } })
    assert.equal((await f.all()).length, trouble ? count : count + 1)
  }
})

test('connect is for the next remote connection only, and a new scenario forgets it', async () => {
  const f = await remote()
  await f.connect(1500, TROUBLE)
  // Docker's own are no connection.
  assert.ok((await f.w.request('space.create', { name: 'd', workspaceId: null, source: { kind: 'docker' } })).ok)
  await f.run('start')
  await f.clock.advance(1500)
  assert.equal((await f.far()).status.kind, 'failed')
  await f.run('start')
  assert.equal((await f.far()).status.kind, 'running')
  await f.connect(1500, TROUBLE)
  await f.w.request('fixture.set', { name: 'remote-failed' })
  await f.run('start')
  assert.equal((await f.far()).status.kind, 'running')
})

test('a connection that ends after the scenario changed, or its computer was removed, does nothing', async () => {
  const changed = await remote()
  await changed.connect(1500, TROUBLE)
  await changed.run('start')
  let made: { ok: boolean } | undefined
  await changed.connect(1500)
  const asked = changed.w.request('space.create', create).then((value) => (made = value))
  await settle()
  await changed.w.request('fixture.set', { name: 'with-remote' })
  const snapshot = structuredClone(await changed.state())
  await changed.clock.advance(1500)
  await asked
  assert.equal(made!.ok, false)
  assert.deepEqual(await changed.state(), snapshot)

  const removed = await remote()
  await removed.connect(1500)
  await removed.run('start')
  await removed.run('delete')
  const after = structuredClone(await removed.state())
  await removed.clock.advance(1500)
  assert.deepEqual(await removed.state(), after)
})
