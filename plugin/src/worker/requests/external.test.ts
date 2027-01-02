import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { startWorker, stopRig, waitHealth, type Rig } from '../testing/rig.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function start(): Promise<Rig> {
  rig = await startWorker()
  await waitHealth(rig)
  return rig
}

const failure = (code: string, message: string) => ({
  ok: false,
  error: { code, message }
})

const hex = (char: string) => char.repeat(64)

test('external.prepare posts an empty body and answers the one-time address', async () => {
  const r = await start()
  const url = `http://127.0.0.1:${r.daemon.port}/x/${hex('a')}`
  r.daemon.override = () => ({ json: { url, expiresAt: 1_060_000 } })
  const answer = await r.worker.request('external.prepare', { spaceId: 'app/1' })
  assert.deepEqual(answer, { ok: true, value: { url, expiresAt: 1_060_000 } })
  const posts = r.requests().filter((request) => request.path.includes('/external'))
  assert.deepEqual(
    posts.map((request) => [request.method, request.path, request.body]),
    [['POST', '/v1/operator/spaces/app%2F1/external', {}]]
  )
  assert.deepEqual(r.worker.logs, [])
})

test('external.prepare refuses an address of another host, port, scheme or path', async () => {
  const r = await start()
  const port = r.daemon.port
  const marker = 'http://127.0.0.1:'
  const wrong = [
    `http://localhost:${port}/x/${hex('a')}`,
    `http://127.0.0.1:${port + 1}/x/${hex('a')}`,
    `https://127.0.0.1:${port}/x/${hex('a')}`,
    `http://127.0.0.1:${port}/y/${hex('a')}`,
    `http://127.0.0.1:${port}/x/${hex('a')}/extra`,
    `http://127.0.0.1:${port}/x/${hex('A')}`,
    `http://127.0.0.1:${port}/x/${'a'.repeat(63)}`,
    `${marker}0${port}/x/${hex('a')}`,
    null
  ]
  for (const url of wrong) {
    r.daemon.override = () => ({ json: { url, expiresAt: 1_060_000 } })
    const answer = await r.worker.request('external.prepare', { spaceId: 'app' })
    assert.deepEqual(answer, failure('backend_failed', errorText('backend_failed')), String(url))
  }
  assert.deepEqual(r.worker.logs, [])
})

test('external.prepare wants a whole expiresAt and a valid answer', async () => {
  const r = await start()
  const url = `http://127.0.0.1:${r.daemon.port}/x/${hex('b')}`
  const bad: unknown[] = [
    null,
    'url',
    {},
    { url, expiresAt: '1000' },
    { url, expiresAt: 1000.5 },
    { url, expiresAt: null },
    { url, expiresAt: -1 },
    { url: 7, expiresAt: 1000 }
  ]
  for (const body of bad) {
    r.daemon.override = () => ({ json: body })
    const answer = await r.worker.request('external.prepare', { spaceId: 'app' })
    assert.deepEqual(answer, failure('backend_failed', errorText('backend_failed')))
  }
  for (const status of [400, 401, 404, 500]) {
    r.daemon.override = () => ({ status, json: { error: { code: 'space_not_running', message: 'The space is not running.' } } })
    const answer = await r.worker.request('external.prepare', { spaceId: 'app' })
    assert.equal((answer as { ok?: unknown }).ok, false, String(status))
  }
})

test('external.prepare checks its input and answers not_ready before the daemon is ready', async () => {
  const r = await startWorker({ spawnBehavior: { kind: 'silent' } })
  rig = r
  const before = r.requests().length
  const answer = await r.worker.request('external.prepare', { spaceId: 'app' })
  assert.deepEqual(answer, failure('not_ready', errorText('not_ready')))
  assert.equal(r.requests().length, before)
  for (const input of [null, {}, { spaceId: '' }, { spaceId: 1 }]) {
    const answer = await r.worker.request('external.prepare', input as never)
    // Null carries no key, so it is refused before it is read.
    const code = input === null ? 'not_from_page' : 'invalid_input'
    assert.deepEqual(answer, failure(code, errorText(code)))
  }
  assert.equal(r.requests().length, before)
})

test('external.prepare never logs its address', async () => {
  const r = await start()
  const secret = `http://127.0.0.1:${r.daemon.port}/x/${hex('c')}`
  r.daemon.override = () => ({ json: { url: `${secret}/bad`, expiresAt: 1_060_000 } })
  const refused = await r.worker.request('external.prepare', { spaceId: 'app' })
  assert.deepEqual(refused, failure('backend_failed', errorText('backend_failed')))
  r.daemon.override = () => ({ json: { url: secret, expiresAt: 1_060_000 } })
  const good = await r.worker.request('external.prepare', { spaceId: 'app' })
  assert.equal((good as { ok?: unknown }).ok, true)
  for (const line of r.worker.logs) assert.equal(line.includes(secret), false)
})
