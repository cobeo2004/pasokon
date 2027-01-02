import { assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import { realDeps } from '../deps.ts'
import type { Connection } from '../sidecar/supervisor.ts'
import { createFakeDaemon, FAKE_OPERATOR_TOKEN, type FakeDaemon } from '../testing/fake-daemon.ts'
import { TIMEOUTS, createClient, type Client } from './client.ts'

async function withClient(run: (daemon: FakeDaemon, client: Client, setConnection: (next: Connection | null) => void, clock: ReturnType<typeof fakeClock>) => Promise<void>) {
  const daemon = await createFakeDaemon()
  const clock = fakeClock(1000)
  let connection: Connection | null = { run: 1, port: daemon.port, token: daemon.token }
  const client = createClient({
    deps: { ...realDeps(), clock },
    connection: () => connection
  })
  try {
    await run(daemon, client, (next) => (connection = next), clock)
  } finally {
    await daemon.close()
  }
}

test('requests carry the operator token and JSON content type, with no Origin', async () => {
  await withClient(async (daemon, client) => {
    const answer = await client.get('/snapshot')
    assert.ok(answer.ok)
    assert.equal(daemon.requests.length, 1)
    const request = daemon.requests[0]!
    assert.equal(request.method, 'GET')
    assert.equal(request.path, '/v1/operator/snapshot')
    assert.equal(request.headers.authorization, `Bearer ${FAKE_OPERATOR_TOKEN}`)
    assert.equal(request.headers['content-type'], 'application/json')
    assert.equal(request.headers.origin, undefined)
    assert.equal(request.headers.host, `127.0.0.1:${daemon.port}`)
  })
})

test('a change posts JSON once and is never sent twice when the daemon hangs up', async () => {
  await withClient(async (daemon, client) => {
    daemon.override = (request) => {
      if (request.path === '/v1/operator/spaces') return { hangUp: true }
      return undefined
    }
    const answer = await client.post('/spaces', { name: 'x', workspace: null })
    assert.equal(answer.ok, false)
    assert.deepEqual(!answer.ok && answer.error, {
      code: 'not_ready',
      message: errorText('not_ready')
    })
    assert.equal(daemon.requests.filter((request) => request.path === '/v1/operator/spaces').length, 1)
    const request = daemon.requests[0]!
    assert.deepEqual(request.body, { name: 'x', workspace: null })
  })
})

test('a daemon that answers nonsense or 9 MiB is backend_failed', async () => {
  await withClient(async (daemon, client) => {
    daemon.override = () => ({ raw: 'this is not json' })
    const nonsense = await client.get('/snapshot')
    assert.deepEqual(!nonsense.ok && nonsense.error, {
      code: 'backend_failed',
      message: errorText('backend_failed')
    })

    daemon.override = () => ({ raw: 'x'.repeat(9 * 1024 * 1024) })
    const huge = await client.get('/snapshot')
    assert.deepEqual(!huge.ok && huge.error, {
      code: 'backend_failed',
      message: errorText('backend_failed')
    })
  })
})

test('every daemon error maps to the contract failure', async () => {
  await withClient(async (daemon, client) => {
    const cases: [number, string, string, string, string][] = [
      [404, 'space_not_found', 'No such Space.', 'space_not_found', 'No such Space.'],
      [409, 'space_busy', 'Busy.', 'space_busy', 'Busy.'],
      [413, 'file_too_large', 'The request is too large.', 'too_large', 'The request is too large.'],
      [409, 'human_in_control', 'Human is in control.', 'space_busy', 'Human is in control.'],
      [500, 'weird_code', 'SECRET thing.', 'backend_failed', errorText('backend_failed')]
    ]
    for (const [status, code, message, expected, expectedMessage] of cases) {
      daemon.override = () => ({ status, json: { error: { code, message } } })
      const answer = await client.get('/snapshot')
      assert.equal(answer.ok, false)
      assert.deepEqual(!answer.ok && answer.error, { code: expected, message: expectedMessage })
      assert.equal(!answer.ok && answer.daemonCode, code)
    }
  })
})

test('a wrong token (401), a 403 without an envelope and no connection are not_ready, and no token reaches an error', async () => {
  await withClient(async (daemon, client, setConnection) => {
    daemon.setToken('some-other-token-SECRET')
    const unauthorized = await client.get('/snapshot')
    assert.deepEqual(!unauthorized.ok && unauthorized.error, {
      code: 'not_ready',
      message: errorText('not_ready')
    })
    assert.ok(!JSON.stringify(unauthorized).includes('some-other-token-SECRET'))
    assert.ok(!JSON.stringify(unauthorized).includes(FAKE_OPERATOR_TOKEN))
    assert.equal(!unauthorized.ok && unauthorized.daemonCode, 'unauthorized')

    daemon.setToken(FAKE_OPERATOR_TOKEN)
    daemon.override = () => ({
      status: 403,
      json: { error: { code: 'forbidden', message: 'Forbidden.' } }
    })
    const forbidden = await client.get('/snapshot')
    assert.deepEqual(!forbidden.ok && forbidden.error, {
      code: 'backend_failed',
      message: errorText('backend_failed')
    })
    assert.equal(!forbidden.ok && forbidden.daemonCode, 'forbidden')

    daemon.override = () => ({
      status: 403,
      json: { error: { code: 'path_not_allowed', message: 'This computer has no workspace yet.' } }
    })
    const path = await client.get('/snapshot')
    assert.deepEqual(!path.ok && path.error, {
      code: 'invalid_input',
      message: 'This computer has no workspace yet.'
    })
    assert.equal(!path.ok && path.daemonCode, 'path_not_allowed')

    daemon.override = () => ({ status: 403, raw: 'no envelope' })
    const bare = await client.get('/snapshot')
    assert.deepEqual(!bare.ok && bare.error, {
      code: 'not_ready',
      message: errorText('not_ready')
    })
    assert.equal(!bare.ok && bare.daemonCode, null)

    setConnection(null)
    const before = daemon.requests.length
    const gone = await client.get('/snapshot')
    assert.deepEqual(!gone.ok && gone.error, {
      code: 'not_ready',
      message: errorText('not_ready')
    })
    assert.equal(daemon.requests.length, before)
    assert.equal(client.ready(), false)
    assert.equal(!gone.ok && gone.daemonCode, null)
  })
})

test('a timeout aborts the request and answers not_ready', async () => {
  await withClient(async (daemon, client, _setConnection, clock) => {
    daemon.override = () => new Promise(() => {})
    const pending = client.get('/snapshot', TIMEOUTS.rest)
    await clock.advance(TIMEOUTS.rest)
    const answer = await pending
    assert.deepEqual(!answer.ok && answer.error, {
      code: 'not_ready',
      message: errorText('not_ready')
    })
    assert.equal(!answer.ok && answer.daemonCode, null)
  })
})

test('a late answer from a replaced run is dropped', async () => {
  await withClient(async (daemon, client, setConnection) => {
    let release: () => void = () => {}
    const gate = new Promise<void>((resolve) => {
      release = resolve
    })
    daemon.override = () =>
      gate.then(() => ({
        json: { torn: true }
      }))
    const pending = client.get('/snapshot')
    setConnection({ run: 2, port: daemon.port, token: daemon.token })
    release()
    const answer = await pending
    assert.deepEqual(!answer.ok && answer.error, {
      code: 'not_ready',
      message: errorText('not_ready')
    })
  })
})

test('the timeouts match the contract: 110 s changes, 40 s poll, 15 s rest', () => {
  assert.deepEqual(TIMEOUTS, { change: 110_000, poll: 40_000, rest: 15_000 })
})
