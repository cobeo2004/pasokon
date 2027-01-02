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

test('space.logs gets the encoded space logs with no body', async () => {
  const r = await start()
  const lines = ['2026-12-31 15:12:30,535 WARN exited: cua-spacesd']
  r.daemon.override = () => ({ json: { lines, truncated: true, extra: 'dropped' } })
  const answer = await r.worker.request('space.logs', { spaceId: 'app/1' })
  assert.deepEqual(answer, { ok: true, value: { lines, truncated: true } })
  const gets = r.requests().filter((request) => request.path.endsWith('/logs'))
  assert.deepEqual(
    gets.map((request) => [request.method, request.path, request.rawBody]),
    [['GET', '/v1/operator/spaces/app%2F1/logs', '']]
  )
  assert.deepEqual(r.worker.logs, [])
})

test('space.logs answers backend_failed for a body that is not lines and truncated', async () => {
  const r = await start()
  const bad: unknown[] = [
    null,
    'lines',
    {},
    { lines: null, truncated: false },
    { lines: 'one', truncated: false },
    { lines: [1], truncated: false },
    { lines: ['one'], truncated: 'false' },
    { lines: ['one'], truncated: 0 },
    { lines: ['one'] },
    { truncated: true },
    { lines: ['one'], truncated: false, extra: true }
  ]
  for (const body of bad.slice(0, -1)) {
    r.daemon.override = () => ({ json: body })
    const answer = await r.worker.request('space.logs', { spaceId: 'app' })
    assert.deepEqual(answer, failure('backend_failed', errorText('backend_failed')), String(body))
  }
  r.daemon.override = () => ({ json: { lines: ['one'], truncated: false, extra: true } })
  const withExtra = await r.worker.request('space.logs', { spaceId: 'app' })
  assert.deepEqual(withExtra, { ok: true, value: { lines: ['one'], truncated: false } })
})

test('space.logs checks its input at the edge and sends nothing for bad input', async () => {
  const r = await start()
  const before = r.requests().length
  // Nothing to carry the page key, which is asked for before the input is looked at.
  const keyless = await r.worker.request('space.logs', null as never)
  assert.equal(!keyless.ok && keyless.error.code, 'not_from_page')
  for (const input of [{}, { spaceId: '' }, { spaceId: 1 }]) {
    const answer = await r.worker.request('space.logs', input as never)
    assert.deepEqual(
      answer,
      failure('invalid_input', errorText('invalid_input')),
      String(JSON.stringify(input))
    )
  }
  assert.equal(r.requests().length, before)
})

test('space.logs passes daemon errors on', async () => {
  const r = await start()
  const cases: [number, { code?: string; message?: string }, { code: string; message: string }][] = [
    [500, { code: 'backend_failed', message: 'The operation timed out.' }, { code: 'backend_failed', message: 'The operation timed out.' }],
    [404, { code: 'space_not_found', message: 'Space not found.' }, { code: 'space_not_found', message: 'Space not found.' }],
    [401, { code: 'unauthorized', message: 'Unauthorized.' }, { code: 'not_ready', message: errorText('not_ready') }],
    [404, {}, { code: 'backend_failed', message: errorText('backend_failed') }]
  ]
  for (const [status, error, expected] of cases) {
    r.daemon.override = () => ({ status, json: { error } })
    const answer = await r.worker.request('space.logs', { spaceId: 'app' })
    assert.deepEqual(
      answer,
      { ok: false, error: expected },
      `${status} ${error.code ?? 'none'}`
    )
  }
  assert.equal(r.worker.logs.length, 0)
})

test('space.logs answers not_ready at once when the daemon is not ready', async () => {
  const r = await startWorker({ spawnBehavior: { kind: 'silent' } })
  rig = r
  const before = r.requests().length
  const answer = await r.worker.request('space.logs', { spaceId: 'app' })
  assert.deepEqual(answer, failure('not_ready', errorText('not_ready')))
  assert.equal(r.requests().length, before)
})

test('space.logs never logs a marker line', async () => {
  const marker = 'LOG-LINE-MARKER-5n3k7q'
  const r = await start()
  r.daemon.override = () => ({ json: { lines: [marker], truncated: false } })
  const good = await r.worker.request('space.logs', { spaceId: 'app' })
  assert.deepEqual(good, { ok: true, value: { lines: [marker], truncated: false } })
  r.daemon.override = () => ({ json: { lines: marker, truncated: false } })
  const bad = await r.worker.request('space.logs', { spaceId: 'app' })
  assert.deepEqual(bad, failure('backend_failed', errorText('backend_failed')))
  const text = JSON.stringify({
    logs: r.worker.logs,
    posts: r.worker.posts,
    requests: r.requests()
  })
  assert.equal(text.includes(marker), false)
})
