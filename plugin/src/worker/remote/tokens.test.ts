import { afterEach, assert, test } from 'orca/testing'
import { createFakeDaemon, type FakeDaemon, type FakeReply } from '../testing/fake-daemon.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, remoteSpace } from '../testing/wire.ts'
import { parseTokens, REMOTE_TOKENS_KEY } from './store.ts'

const TOKEN = 'REMOTE-TOKEN-ONE'
const TOKEN_TWO = 'REMOTE-TOKEN-TWO'
const NEW_TOKEN = 'REMOTE-TOKEN-NEW'
const remote = (id: string) => remoteSpace(id)
const secret = (tokens: Record<string, string>) => ({ [REMOTE_TOKENS_KEY]: JSON.stringify(tokens) })
const tokenSends = (r: Rig, id: string) =>
  r.requests().filter(
    (q) => q.method === 'PUT' && q.path === `/v1/operator/spaces/${encodeURIComponent(id)}/token`
  )
const stored = (r: Rig): Record<string, string> =>
  parseTokens(r.host.data().secrets[REMOTE_TOKENS_KEY])
async function turns(count: number): Promise<void> {
  for (let i = 0; i < count; i++) await new Promise<void>((resolve) => setImmediate(resolve))
}
async function waitSnapshot(r: Rig, daemon: FakeDaemon, from: number): Promise<void> {
  const version = daemon.version()
  await until(
    () => r.requests().slice(from).some((q) => q.method === 'GET' &&
      q.path === '/v1/operator/snapshot' && q.query.after === String(version)),
    (found) => found
  )
}
let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('a token is sent once per run and again after a service restart', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot({ spaces: [remote('far-1')] }) })
  const r = await startWorker({ daemon, secrets: secret({ 'far-1': TOKEN }) })
  rig = r
  await waitHealth(r)
  const sends = () => tokenSends(r, 'far-1')
  await until(sends, (list) => list.length >= 1)
  assert.deepEqual(sends()[0]!.body, { token: TOKEN })

  const before = r.requests().length
  daemon.bump()
  await waitSnapshot(r, daemon, before)
  assert.equal(sends().length, 1, 'a later snapshot does not send it again')

  r.spawner.children[0]!.child.close(1)
  await r.clock.advance(1_000)
  await until(sends, (list) => list.length >= 2)
  assert.deepEqual(sends()[1]!.body, { token: TOKEN })
  const afterRestart = r.requests().length
  daemon.bump()
  await waitSnapshot(r, daemon, afterRestart)
  assert.equal(sends().length, 2)
})

test('a remote computer with no saved token gets null once', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot({ spaces: [remote('far-1')] }) })
  const r = await startWorker({ daemon, secrets: secret({}) })
  rig = r
  await waitHealth(r)
  const sends = () => tokenSends(r, 'far-1')
  await until(sends, (list) => list.length >= 1)
  assert.deepEqual(sends()[0]!.body, { token: null })
  const before = r.requests().length
  daemon.bump()
  await waitSnapshot(r, daemon, before)
  assert.equal(sends().length, 1)
})

test('a refused token PUT is tried again at the next snapshot', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot({ spaces: [remote('far-1')] }) })
  let failures = 0
  daemon.override = (request) => {
    if (request.method === 'PUT' && request.path === '/v1/operator/spaces/far-1/token' &&
      failures === 0) {
      failures += 1
      return { status: 500, json: { error: { code: 'backend_failed', message: 'No.' } } }
    }
    return undefined
  }
  const r = await startWorker({ daemon, secrets: secret({ 'far-1': TOKEN }) })
  rig = r
  await waitHealth(r)
  const sends = () => tokenSends(r, 'far-1')
  await until(sends, (list) => list.length >= 1)
  await turns(30)
  const before = r.requests().length
  daemon.bump()
  await waitSnapshot(r, daemon, before)
  await until(sends, (list) => list.length >= 2)
  assert.deepEqual(sends()[1]!.body, { token: TOKEN })
})

test('a snapshot that shows a new Space before create answers sends no null', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot() })
  let posted = false
  let release: (reply: FakeReply) => void = () => {}
  const waiting = new Promise<FakeReply>((resolve) => { release = resolve })
  daemon.override = (request) => {
    if (request.method === 'POST' && request.path === '/v1/operator/spaces') {
      posted = true
      return waiting
    }
    return undefined
  }
  const r = await startWorker({ daemon, secrets: secret({}) })
  rig = r
  await waitHealth(r)
  await waitSnapshot(r, daemon, 0)
  const creating = r.worker.request('space.create', {
    name: 'Far', workspaceId: null,
    source: { kind: 'remote', url: 'https://box.example', token: NEW_TOKEN }
  })
  await until(() => posted, (value) => value)
  const beforeRequests = r.requests().length
  const beforeGets = r.host.callsOf('secrets.get').length
  daemon.update({ spaces: [remote('far-new')] })
  await waitSnapshot(r, daemon, beforeRequests)
  await until(() => r.host.callsOf('secrets.get').length, (count) => count > beforeGets)
  assert.equal(tokenSends(r, 'far-new').length, 0, 'no null while the create is in flight')

  release({ json: { spaceId: 'far-new' } })
  assert.deepEqual(await creating, { ok: true, value: { spaceId: 'far-new' } })
  await until(() => stored(r)['far-new'], (value) => value === NEW_TOKEN)
  assert.equal(tokenSends(r, 'far-new').length, 0, 'the created id counts as sent')
  const before = r.requests().length
  daemon.bump()
  await waitSnapshot(r, daemon, before)
  assert.equal(tokenSends(r, 'far-new').length, 0)
  assert.equal(stored(r)['far-new'], NEW_TOKEN)
})

test('a computer that left the snapshot loses its token', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [remote('far-1'), remote('far-2')] })
  })
  const r = await startWorker({
    daemon, secrets: secret({ 'far-1': TOKEN, 'far-2': TOKEN_TWO })
  })
  rig = r
  await waitHealth(r)
  await until(() => tokenSends(r, 'far-2').length, (count) => count >= 1)
  let before = r.requests().length
  daemon.update({ spaces: [remote('far-1')] })
  await waitSnapshot(r, daemon, before)
  await until(() => stored(r), (tokens) => tokens['far-2'] === undefined)
  assert.deepEqual(stored(r), { 'far-1': TOKEN })
  before = r.requests().length
  daemon.update({ spaces: [] })
  await waitSnapshot(r, daemon, before)
  await until(() => r.host.data().secrets[REMOTE_TOKENS_KEY], (value) => value === undefined)
})

test('a fresh id is not cleaned by an older snapshot', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot() })
  daemon.override = (request) =>
    request.method === 'POST' && request.path === '/v1/operator/spaces'
      ? { json: { spaceId: 'new-1' } } : undefined
  const r = await startWorker({ daemon, secrets: secret({}) })
  rig = r
  await waitHealth(r)
  await waitSnapshot(r, daemon, 0)
  const created = await r.worker.request('space.create', {
    name: 'New', workspaceId: null,
    source: { kind: 'remote', url: 'https://box.example', token: NEW_TOKEN }
  })
  assert.deepEqual(created, { ok: true, value: { spaceId: 'new-1' } })
  await until(() => stored(r)['new-1'], (value) => value === NEW_TOKEN)

  let before = r.requests().length
  let beforeGets = r.host.callsOf('secrets.get').length
  daemon.bump()
  await waitSnapshot(r, daemon, before)
  await until(() => r.host.callsOf('secrets.get').length, (count) => count > beforeGets)
  assert.equal(stored(r)['new-1'], NEW_TOKEN, 'the older snapshot keeps the fresh id')
  before = r.requests().length
  beforeGets = r.host.callsOf('secrets.get').length
  daemon.update({ spaces: [remote('new-1')] })
  await waitSnapshot(r, daemon, before)
  await until(() => r.host.callsOf('secrets.get').length, (count) => count > beforeGets)
  assert.equal(stored(r)['new-1'], NEW_TOKEN)
  assert.equal(tokenSends(r, 'new-1').length, 0, 'a created id counts as sent')
  before = r.requests().length
  daemon.update({ spaces: [] })
  await waitSnapshot(r, daemon, before)
  await until(() => stored(r)['new-1'], (value) => value === undefined)
})

test('nothing is cleaned while stateSetAside is true', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [remote('far-1')], stateSetAside: true })
  })
  const r = await startWorker({ daemon, secrets: secret({ 'far-1': TOKEN, 'far-2': TOKEN_TWO }) })
  rig = r
  await waitHealth(r)
  await until(() => tokenSends(r, 'far-1').length, (count) => count >= 1)
  assert.deepEqual(stored(r), { 'far-1': TOKEN, 'far-2': TOKEN_TWO })
  const before = r.requests().length
  daemon.update({ spaces: [remote('far-1')], stateSetAside: false })
  await waitSnapshot(r, daemon, before)
  await until(() => stored(r), (tokens) => tokens['far-2'] === undefined)
  assert.deepEqual(stored(r), { 'far-1': TOKEN })
})

test('nothing is sent or cleaned after deactivate', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot({ spaces: [remote('far-1')] }) })
  const r = await startWorker({ daemon, secrets: secret({ 'far-1': TOKEN, 'far-2': TOKEN_TWO }) })
  rig = r
  await waitHealth(r)
  await until(() => tokenSends(r, 'far-1').length, (count) => count >= 1)
  await until(() => stored(r)['far-2'], (value) => value === undefined)
  await r.worker.deactivate()
  const before = r.requests().length
  const kept = stored(r)
  daemon.update({ spaces: [remote('far-1'), remote('far-2')] })
  await turns(50)
  assert.equal(r.requests().length, before)
  assert.equal(tokenSends(r, 'far-2').length, 0)
  assert.deepEqual(stored(r), kept)
  await r.stop()
  rig = null
})
