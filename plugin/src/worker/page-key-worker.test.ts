import { afterEach, assert, test } from 'orca/testing'
import { PAGE_KEY_SECRET, type Result } from '../protocol.ts'
import { settle } from '../ui/testing/fake-clock.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from './testing/rig.ts'

const NOT_FROM_PAGE = { code: 'not_from_page', message: 'Press it again in Pasokon.' }
const NOT_FROM_PAGE_ANSWER = { ok: false, error: NOT_FROM_PAGE }
const NOT_YET = { code: 'not_supported', message: "This isn't here yet." }

let rig: Rig | null = null
// A failing assertion must not print a page key.
const withoutKey = (input: unknown) => JSON.stringify(input, (name, value) => (name === 'pageKey' ? typeof value : value))
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function keyOf(r: Rig): Promise<string> {
  const value = await until(
    () => r.host.data().secrets[PAGE_KEY_SECRET],
    (candidate) => typeof candidate === 'string'
  )
  if (typeof value !== 'string') throw new Error('the page key was not written')
  return value
}

async function ready(options: Parameters<typeof startWorker>[0] = {}): Promise<Rig> {
  rig = await startWorker(options)
  await waitHealth(rig)
  return rig
}

test('a worker start writes a new 64-character hex page key each time', async () => {
  const first = await ready()
  const keyOne = await keyOf(first)
  assert.match(keyOne, /^[0-9a-f]{64}$/)
  await stopRig(rig)
  rig = null

  const second = await ready()
  const keyTwo = await keyOf(second)
  assert.match(keyTwo, /^[0-9a-f]{64}$/)
  assert.notEqual(keyOne, keyTwo)
})

test('soft requests accept ok and missing, and refuse wrong before the service', async () => {
  const r = await ready()
  const key = await keyOf(r)
  assert.deepEqual(
    await r.worker.request('clipboard.send', { spaceId: 'app', pageKey: key }),
    { ok: true, value: { bytes: 0 } }
  )
  assert.deepEqual(
    await r.worker.request('clipboard.fetch', { spaceId: 'app' }),
    { ok: true, value: { bytes: 0 } }
  )
  assert.deepEqual(
    await r.worker.request('clipboard.send', { spaceId: 'app', pageKey: null as never }),
    { ok: true, value: { bytes: 0 } }
  )
  const clipboards = () => r.requests().filter((request) => request.path.includes('/clipboard/')).length
  for (const key of ['', 'wrong-key', 'k'.repeat(64), 3]) {
    const before = clipboards()
    const answer = await r.worker.request('clipboard.send', { spaceId: 'app', pageKey: key } as never)
    assert.deepEqual(answer, NOT_FROM_PAGE_ANSWER, String(key))
    assert.equal(clipboards(), before, `wrong key ${String(key)} sent a request`)
  }
})

test('strict requests accept only ok and refuse missing, null, empty and wrong keys', async () => {
  const r = await ready()
  const key = await keyOf(r)
  const cases: [string, unknown, unknown][] = [
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: key }, NOT_YET],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null }, NOT_FROM_PAGE],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: null }, NOT_FROM_PAGE],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: '' }, NOT_FROM_PAGE],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: 'wrong-key' }, NOT_FROM_PAGE],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: '0'.repeat(64) }, NOT_FROM_PAGE],
    ['project.port', { spaceId: 'app', port: null, pageKey: key }, NOT_YET],
    ['project.port', { spaceId: 'app', port: null }, NOT_FROM_PAGE],
    ['project.port', { spaceId: 'app', port: null, pageKey: null }, NOT_FROM_PAGE],
    ['project.port', { spaceId: 'app', port: null, pageKey: '' }, NOT_FROM_PAGE],
    ['project.port', { spaceId: 'app', port: null, pageKey: 3 }, NOT_FROM_PAGE]
  ]
  for (const [name, input, expected] of cases) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, { ok: false, error: expected }, `${name} ${withoutKey(input)}`)
  }
})

test('an unavailable page key passes soft requests and refuses strict ones', async () => {
  const r = await ready({
    hostResults: { 'secrets.protection': { status: 'unavailable' } }
  })
  assert.deepEqual(
    await r.worker.request('clipboard.send', { spaceId: 'app' }),
    { ok: true, value: { bytes: 0 } }
  )
  assert.deepEqual(
    await r.worker.request('clipboard.send', { spaceId: 'app', pageKey: 'wrong' }),
    { ok: true, value: { bytes: 0 } }
  )
  for (const [name, input] of [
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: 'wrong' }],
    ['project.port', { spaceId: 'app', port: null, pageKey: 'wrong' }],
    ['project.port', { spaceId: 'app', port: null }]
  ] as const) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, NOT_FROM_PAGE_ANSWER, name)
  }
})

test('a slow store holds requests at most 3 seconds, then counts unavailable', async () => {
  let release: (value: unknown) => void = () => {}
  const r = await startWorker({
    hostResults: {
      'secrets.protection': () => new Promise((resolve) => { release = resolve })
    }
  })
  rig = r
  await until(
    () => r.requests().some((request) => request.path === '/v1/operator/snapshot'),
    (found) => found
  )
  let soft: unknown = null
  let strict: unknown = null
  const softRequest = r.worker.request('clipboard.send', { spaceId: 'app' })
  void softRequest.then((answer) => { soft = answer })
  const strictRequest = r.worker.request('project.port', { spaceId: 'app', port: null, pageKey: 'wrong' })
  void strictRequest.then((answer) => { strict = answer })
  const clipboards = () => r.requests().filter((request) => request.path.includes('/clipboard/')).length
  const before = clipboards()
  await r.clock.advance(2_999)
  await settle()
  assert.equal(soft, null)
  assert.equal(strict, null)
  assert.equal(clipboards(), before)
  await r.clock.advance(1)
  await until(clipboards, (count) => count > before)
  assert.equal(soft, null, 'the test worker waits for the pending host call')
  release({ status: 'os-keyring' })
  await settle()
  assert.deepEqual(await softRequest, { ok: true, value: { bytes: 0 } })
  assert.deepEqual(await strictRequest, NOT_FROM_PAGE_ANSWER)
})

test('a failing store counts unavailable and retries after 1 s, 5 s and then every 30 s', async () => {
  const r = await ready({
    hostResults: { 'secrets.set': () => { throw new Error('vault refused') } }
  })
  await until(() => r.host.callsOf('secrets.set').length, (count) => count >= 1)
  assert.deepEqual(
    await r.worker.request('clipboard.send', { spaceId: 'app' }),
    { ok: true, value: { bytes: 0 } }
  )
  assert.deepEqual(
    await r.worker.request('project.port', { spaceId: 'app', port: null } as never),
    NOT_FROM_PAGE_ANSWER
  )
  const writes = r.host.callsOf('secrets.set').length
  await r.clock.advance(999)
  assert.equal(r.host.callsOf('secrets.set').length, writes)
  await r.clock.advance(1)
  assert.equal(r.host.callsOf('secrets.set').length, writes + 1)
  await r.clock.advance(4_999)
  assert.equal(r.host.callsOf('secrets.set').length, writes + 1)
  await r.clock.advance(1)
  assert.equal(r.host.callsOf('secrets.set').length, writes + 2)
  await r.clock.advance(60_000)
  assert.equal(r.host.callsOf('secrets.set').length, writes + 4)
})

test('the page key reaches no log, post, Snapshot, answer or error', async () => {
  const r = await ready()
  const key = await keyOf(r)
  const answers: Result<unknown>[] = []
  answers.push(await r.worker.request('clipboard.send', { spaceId: 'app', pageKey: key }))
  answers.push(await r.worker.request('lease.handBack', {
    spaceId: 'app',
    epoch: 1,
    note: '',
    pageKey: 'wrong-key'
  }))
  answers.push(await r.worker.request('project.port', { spaceId: 'app', port: null, pageKey: key }))
  const snapshot = await r.worker.request('state.get')
  const texts = {
    logs: r.worker.logs.join('\n'),
    posts: JSON.stringify(r.worker.posts),
    snapshot: JSON.stringify(snapshot),
    answers: JSON.stringify(answers),
    errors: JSON.stringify(answers.filter((answer) => !answer.ok).map((answer) => !answer.ok && answer.error)),
    requests: JSON.stringify(r.requests()),
    refusals: JSON.stringify(r.worker.refusals),
    otherHostCalls: JSON.stringify(r.host.calls.filter((call) => call.method !== 'secrets.set'))
  }
  for (const [name, text] of Object.entries(texts)) {
    assert.equal(text.includes(key), false, `${name} has the page key`)
  }
})
