import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { clipboardItems } from '../../ui/tab/menus/clipboard-model.ts'
import { settle } from '../../ui/testing/fake-clock.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { startWorker, stopRig, waitHealth, type Rig } from '../testing/rig.ts'
import { daemonSnapshot, daemonSpace, humanLease } from '../testing/wire.ts'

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

const failure = (code: string, message: string) => ({
  ok: false,
  error: { code, message: typeof message === 'string' ? message : errorText('invalid_input') }
})

test('clipboard.send and clipboard.fetch post an empty body and answer the byte count', async () => {
  const r = await start()
  const daemon = r.daemon
  daemon.override = (request) => {
    if (request.path.endsWith('/clipboard/send')) return { json: { bytes: 12 } }
    if (request.path.endsWith('/clipboard/fetch')) return { json: { bytes: 7 } }
    return undefined
  }
  const sent = await r.worker.request('clipboard.send', { spaceId: 'app/1' })
  assert.deepEqual(sent, { ok: true, value: { bytes: 12 } })
  const fetched = await r.worker.request('clipboard.fetch', { spaceId: 'app/1' })
  assert.deepEqual(fetched, { ok: true, value: { bytes: 7 } })
  const posts = r.requests().filter((request) => request.path.includes('/clipboard/'))
  assert.deepEqual(
    posts.map((request) => [request.method, request.path, request.body]),
    [
      ['POST', '/v1/operator/spaces/app%2F1/clipboard/send', {}],
      ['POST', '/v1/operator/spaces/app%2F1/clipboard/fetch', {}]
    ]
  )
})

test('the fake daemon answers both routes with zero bytes by default', async () => {
  const r = await start()
  for (const name of ['clipboard.send', 'clipboard.fetch'] as const) {
    const answer = await r.worker.request(name, { spaceId: 'app' })
    assert.deepEqual(answer, { ok: true, value: { bytes: 0 } }, name)
  }
})

test('each daemon error keeps its contract code and message', async () => {
  const r = await start()
  const cases: [number, { code?: string; message?: string }, { code: string; message: string }][] = [
    [409, { code: 'stale_lease', message: 'The lease has changed.' }, { code: 'stale_lease', message: 'The lease has changed.' }],
    [409, { code: 'space_not_running', message: 'The space is not running.' }, { code: 'space_not_running', message: 'The space is not running.' }],
    [400, { code: 'invalid_input', message: "That computer's clipboard could not be copied as text." }, { code: 'invalid_input', message: "That computer's clipboard could not be copied as text." }],
    [413, { code: 'file_too_large', message: 'The clipboard holds more than 1 MB of text.' }, { code: 'too_large', message: 'The clipboard holds more than 1 MB of text.' }],
    [500, { code: 'backend_failed', message: 'Your clipboard could not be read.' }, { code: 'backend_failed', message: 'Your clipboard could not be read.' }],
    [409, { code: 'human_in_control', message: 'Human is in control.' }, { code: 'space_busy', message: 'Human is in control.' }],
    [401, { code: 'unauthorized', message: 'Unauthorized.' }, { code: 'not_ready', message: errorText('not_ready') }],
    [403, { code: 'path_not_allowed', message: 'This computer has no workspace yet.' }, { code: 'invalid_input', message: 'This computer has no workspace yet.' }],
    [403, { code: 'forbidden', message: 'Forbidden.' }, { code: 'backend_failed', message: errorText('backend_failed') }],
    [404, {}, { code: 'backend_failed', message: errorText('backend_failed') }]
  ]
  for (const [status, error, expected] of cases) {
    r.daemon.override = () => ({ status, json: { error } })
    for (const name of ['clipboard.send', 'clipboard.fetch'] as const) {
      const answer = await r.worker.request(name, { spaceId: 'app' })
      assert.deepEqual(answer, { ok: false, error: expected }, `${name} ${status} ${error.code ?? 'none'}`)
    }
  }
  assert.equal(r.worker.logs.length, 0)
})

test('a wrong answer is backend_failed and input mistakes stay local', async () => {
  const r = await start()
  const wrong: unknown[] = [
    null,
    'bytes',
    {},
    { bytes: -1 },
    { bytes: 1.5 },
    { bytes: '3' },
    { bytes: null }
  ]
  for (const body of wrong) {
    r.daemon.override = () => ({ json: body })
    for (const name of ['clipboard.send', 'clipboard.fetch'] as const) {
      const answer = await r.worker.request(name, { spaceId: 'app' })
      assert.deepEqual(answer, failure('backend_failed', errorText('backend_failed')), name)
    }
  }
  r.daemon.override = null
  const before = r.requests().length
  for (const input of [null, {}, { spaceId: '' }, { spaceId: 1 }]) {
    for (const name of ['clipboard.send', 'clipboard.fetch'] as const) {
      const answer = await r.worker.request(name, input as never)
      // Null carries no key, so it is refused before it is read.
      const code = input === null ? 'not_from_page' : 'invalid_input'
      assert.deepEqual(answer, failure(code, errorText(code)), name)
    }
  }
  assert.equal(r.requests().length, before)
})

test('clipboard requests answer not_ready at once when the daemon is not ready', async () => {
  const r = await startWorker({ spawnBehavior: { kind: 'silent' } })
  rig = r
  for (const name of ['clipboard.send', 'clipboard.fetch'] as const) {
    const answer = await r.worker.request(name, { spaceId: 'app' })
    assert.deepEqual(answer, failure('not_ready', errorText('not_ready')), name)
  }
  assert.equal(r.requests().length, 0)
})

test('a request that never answers gives up after 30 seconds', async () => {
  const r = await start()
  r.daemon.override = (request) =>
    request.path.endsWith('/clipboard/send') ? (new Promise(() => {}) as never) : undefined
  let settled: unknown = null
  const pending = r.worker.request('clipboard.send', { spaceId: 'app' })
  void pending.then((answer) => {
    settled = answer
  })
  await r.clock.advance(29_999)
  await settle()
  assert.equal(settled, null)
  await r.clock.advance(1)
  assert.deepEqual(await pending, failure('not_ready', errorText('not_ready')))
})

test('no clipboard text reaches a log, a post or the answer', async () => {
  const marker = 'CLIPBOARD-TEXT-MARKER-8x7w6v'
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app', { lease: humanLease() })] })
  })
  const r = await startWorker({ daemon })
  rig = r
  await waitHealth(r)
  daemon.override = (request) =>
    request.path.includes('/clipboard/') ? { json: { bytes: 5, text: marker } } : undefined
  const answer = await r.worker.request('clipboard.send', { spaceId: 'app' })
  assert.deepEqual(answer, { ok: true, value: { bytes: 5 } })
  const text = JSON.stringify({
    answer,
    logs: r.worker.logs,
    posts: r.worker.posts,
    requests: r.requests()
  })
  assert.equal(text.includes(marker), false)
})

test('the tab clipboard menu shows both items for a person in control', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app', { lease: humanLease() })] })
  })
  const r = await startWorker({ daemon })
  rig = r
  await waitHealth(r)
  const snapshot = await r.worker.request('state.get')
  const space = snapshot.spaces.find((candidate) => candidate.id === 'app')
  assert.ok(space)
  assert.equal(space.can.clipboard, true)
  const items = clipboardItems(space, {
    controlling: true,
    handing: false,
    lost: false,
    ready: true,
    working: false
  })
  assert.deepEqual(
    items.map((item) => [item.op, item.label, item.disabled]),
    [
      ['send', 'Send my clipboard to this computer', null],
      ['fetch', "Copy this computer's clipboard to my Mac", null]
    ]
  )
})
