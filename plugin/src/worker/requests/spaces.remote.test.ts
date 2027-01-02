import { afterEach, assert, test } from 'orca/testing'
import type { PluginRequestInput } from 'orca'
import { errorText } from '../../ui/core/result.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { startWorker, stopRig, until, waitHealth, waitVault, type Rig } from '../testing/rig.ts'
import { daemonSnapshot } from '../testing/wire.ts'
import { parseTokens, REMOTE_TOKENS_KEY } from '../remote/store.ts'
import { REMOTE_CREATE_TIMEOUT_MS } from './spaces.ts'

const TOKEN = 'REMOTE-TOKEN-SECRET'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function start(options: Parameters<typeof startWorker>[0] = {}): Promise<Rig> {
  rig = await startWorker(options)
  await waitHealth(rig)
  return rig
}

const createRequests = (r: Rig) =>
  r.requests().filter((request) => request.method === 'POST' && request.path === '/v1/operator/spaces')

const remoteInput: Omit<PluginRequestInput<'space.create'>, 'pageKey'> = {
  name: 'Box',
  workspaceId: 'ws-local',
  source: { kind: 'remote', url: '  https://box.example  ', token: `  ${TOKEN}  ` }
}

test('space.create sends a remote body, saves the trimmed token and answers the id', async () => {
  const r = await start({ secrets: { [REMOTE_TOKENS_KEY]: '{}' } })
  const answer = await r.worker.request('space.create', remoteInput)
  assert.deepEqual(answer, { ok: true, value: { spaceId: 'space-created' } })
  assert.equal(createRequests(r).length, 1)
  assert.deepEqual(createRequests(r)[0]!.body, {
    name: 'Box',
    workspace: { id: 'ws-local', name: 'local', path: '/tmp/pasokon-ws' },
    remote: { url: 'https://box.example', token: TOKEN }
  })
  assert.deepEqual(parseTokens(r.host.data().secrets[REMOTE_TOKENS_KEY]), {
    'space-created': TOKEN
  })
  assert.equal(JSON.stringify(answer).includes(TOKEN), false)
})

test('remote validation keeps name, workspace and type checks and refuses blank url or token', async () => {
  const r = await start()
  const bad: unknown[] = [
    { ...remoteInput, name: ' ' },
    { ...remoteInput, name: 'x'.repeat(81) },
    { ...remoteInput, workspaceId: 4 },
    { ...remoteInput, source: { kind: 'remote', url: '   ', token: TOKEN } },
    { ...remoteInput, source: { kind: 'remote', url: 'https://box.example', token: ' \t ' } },
    { ...remoteInput, source: { kind: 'remote', url: 4, token: TOKEN } },
    { ...remoteInput, source: { kind: 'remote', url: 'https://box.example', token: null } },
    { ...remoteInput, source: { kind: 'remote', url: 'https://box.example' } }
  ]
  for (const input of bad) {
    const answer = await r.worker.request('space.create', input as never)
    assert.equal(!answer.ok && answer.error.code, 'invalid_input')
  }
  assert.equal(createRequests(r).length, 0)

  const unknown = await r.worker.request('space.create', {
    ...remoteInput,
    workspaceId: 'nope'
  })
  assert.deepEqual(unknown, {
    ok: false,
    error: { code: 'no_local_workspace', message: errorText('no_local_workspace') }
  })
  assert.equal(createRequests(r).length, 0)
})

test('a remote create answers not_ready before the service is ready and sends nothing', async () => {
  const r = await startWorker({ spawnBehavior: { kind: 'silent' } })
  rig = r
  await waitVault(r)
  const before = r.host.calls.length
  const answer = await r.worker.request('space.create', remoteInput)
  assert.deepEqual(answer, {
    ok: false,
    error: { code: 'not_ready', message: errorText('not_ready') }
  })
  assert.equal(r.requests().length, 0)
  assert.equal(
    r.host.calls.slice(before).some((call) => call.method.startsWith('secrets.')),
    false
  )
})

test('an unprotected Orca refuses the remote create before any service request', async () => {
  const r = await start({ hostResults: { 'secrets.protection': { status: 'unavailable' } } })
  const answer = await r.worker.request('space.create', remoteInput)
  assert.deepEqual(answer, {
    ok: false,
    error: {
      code: 'backend_failed',
      message: 'Orca cannot keep the token safe on this Mac, so nothing was added.'
    }
  })
  assert.equal(createRequests(r).length, 0)
  assert.equal(r.host.callsOf('secrets.set').length, 0)
  assert.equal(r.host.data().secrets[REMOTE_TOKENS_KEY], undefined)
})

test('a service refusal passes its sentence through and stores no token', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot() })
  daemon.override = (request) =>
    request.method === 'POST' && request.path === '/v1/operator/spaces'
      ? {
          status: 400,
          json: { error: { code: 'invalid_input', message: 'The computer refused the token.' } }
        }
      : undefined
  const r = await start({ daemon })
  const answer = await r.worker.request('space.create', remoteInput)
  assert.deepEqual(answer, {
    ok: false,
    error: { code: 'invalid_input', message: 'The computer refused the token.' }
  })
  assert.equal(createRequests(r).length, 1)
  assert.equal(
    r.host.calls.some((call) =>
      call.method === 'secrets.set' &&
      (call.params as { key?: unknown } | undefined)?.key === REMOTE_TOKENS_KEY
    ),
    false
  )
  assert.equal(r.host.data().secrets[REMOTE_TOKENS_KEY], undefined)
  assert.equal(JSON.stringify(answer).includes(TOKEN), false)
})

test('a malformed create answer is backend_failed and saves nothing', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot() })
  daemon.override = (request) =>
    request.method === 'POST' && request.path === '/v1/operator/spaces'
      ? { json: { nope: true } }
      : undefined
  const r = await start({ daemon })
  const answer = await r.worker.request('space.create', remoteInput)
  assert.deepEqual(answer, {
    ok: false,
    error: { code: 'backend_failed', message: errorText('backend_failed') }
  })
  assert.equal(createRequests(r).length, 1)
  assert.equal(
    r.host.calls.some((call) =>
      call.method === 'secrets.set' &&
      (call.params as { key?: unknown } | undefined)?.key === REMOTE_TOKENS_KEY
    ),
    false
  )
})

test('a failed save whose delete is refused does not say the computer is gone', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot() })
  daemon.override = (request) =>
    request.method === 'POST' && request.path.endsWith('/run')
      ? { status: 500, json: { error: { code: 'backend_failed', message: 'No.' } } }
      : undefined
  const r = await start({
    daemon,
    hostResults: {
      'secrets.set': () => {
        throw new Error('vault refused')
      }
    }
  })
  assert.deepEqual(await r.worker.request('space.create', remoteInput), {
    ok: false,
    error: {
      code: 'backend_failed',
      message: 'Orca could not save the token. If the computer is in the list, remove it, then try again.'
    }
  })
})

test('a failed save deletes the computer and answers the fixed message', async () => {
  const r = await start({
    hostResults: {
      'secrets.set': () => {
        throw new Error('vault refused')
      }
    }
  })
  const answer = await r.worker.request('space.create', remoteInput)
  assert.deepEqual(answer, {
    ok: false,
    error: {
      code: 'backend_failed',
      message: 'Orca could not save the token, so the computer was not added. Try again.'
    }
  })
  assert.equal(createRequests(r).length, 1)
  const deletes = r.requests().filter((request) => request.path.endsWith('/run'))
  assert.equal(deletes.length, 1)
  assert.equal(deletes[0]!.method, 'POST')
  assert.equal(deletes[0]!.path, '/v1/operator/spaces/space-created/run')
  assert.deepEqual(deletes[0]!.body, { op: 'delete' })
  assert.equal(r.host.data().secrets[REMOTE_TOKENS_KEY], undefined)
  assert.equal(JSON.stringify(answer).includes(TOKEN), false)
  assert.equal(r.worker.logs.join('\n').includes(TOKEN), false)
})

test('a remote create that the service never answers gives up after 45 seconds', async () => {
  const daemon = await createFakeDaemon({ snapshot: daemonSnapshot() })
  daemon.override = (request) =>
    request.method === 'POST' && request.path === '/v1/operator/spaces'
      ? new Promise(() => {})
      : undefined
  const r = await start({ daemon })
  const pending = r.worker.request('space.create', remoteInput)
  await until(() => createRequests(r).length, (count) => count >= 1)
  await r.clock.advance(REMOTE_CREATE_TIMEOUT_MS)
  assert.deepEqual(await pending, {
    ok: false,
    error: { code: 'not_ready', message: errorText('not_ready') }
  })
  assert.equal(createRequests(r).length, 1)
})

test('Docker creation sends no remote field and touches no secret', async () => {
  const r = await start()
  const before = r.host.calls.length
  const answer = await r.worker.request('space.create', {
    name: 'Docker Box',
    workspaceId: null,
    source: { kind: 'docker' }
  })
  assert.deepEqual(answer, { ok: true, value: { spaceId: 'space-created' } })
  assert.deepEqual(createRequests(r)[0]!.body, { name: 'Docker Box', workspace: null })
  assert.deepEqual(
    r.host.calls.slice(before).filter((call) => call.method.startsWith('secrets.')),
    []
  )
})
