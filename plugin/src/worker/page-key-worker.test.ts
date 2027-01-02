import { afterEach, assert, test } from 'orca/testing'
import { PAGE_KEY_SECRET, type Result } from '../protocol.ts'
import { settle } from '../ui/testing/fake-clock.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from './testing/rig.ts'

const NOT_FROM_PAGE = { code: 'not_from_page', message: 'Press it again in Pasokon.' }
const NOT_FROM_PAGE_ANSWER = { ok: false, error: NOT_FROM_PAGE }
const OK = { ok: true, value: null }
const NEEDS_SECRETS_ANSWER = {
  ok: false,
  error: {
    code: 'not_supported',
    message: "This needs Orca to keep secrets safely on this Mac, and it can't right now."
  }
}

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

// These tests say for themselves which key a request carries.
async function ready(options: Parameters<typeof startWorker>[0] = {}): Promise<Rig> {
  rig = await startWorker({ keyed: false, ...options })
  await waitHealth(rig)
  return rig
}

test('a worker start writes a new 64-character hex page key each time', async () => {
  const first = await ready()
  const keyOne = await keyOf(first)
  assert.ok(/^[0-9a-f]{64}$/.test(keyOne), 'the first key is 64 hex characters')
  await stopRig(rig)
  rig = null

  const second = await ready()
  const keyTwo = await keyOf(second)
  assert.ok(/^[0-9a-f]{64}$/.test(keyTwo), 'the second key is 64 hex characters')
  assert.ok(keyOne !== keyTwo, 'the next one is another')
})

test('soft requests accept only the key, and refuse any other before the service', async () => {
  const r = await ready()
  const key = await keyOf(r)
  assert.deepEqual(
    await r.worker.request('clipboard.send', { spaceId: 'app', pageKey: key }),
    { ok: true, value: { bytes: 0 } }
  )
  const clipboards = () => r.requests().filter((request) => request.path.includes('/clipboard/')).length
  const before = clipboards()
  for (const [label, input] of [
    ['none', { spaceId: 'app' }],
    ['null', { spaceId: 'app', pageKey: null }],
    ['empty', { spaceId: 'app', pageKey: '' }],
    ['wrong', { spaceId: 'app', pageKey: 'wrong-key' }],
    ['same length', { spaceId: 'app', pageKey: 'k'.repeat(64) }],
    ['a number', { spaceId: 'app', pageKey: 3 }]
  ] as const) {
    const answer = await r.worker.request('clipboard.send', input as never)
    assert.deepEqual(answer, NOT_FROM_PAGE_ANSWER, label)
  }
  assert.equal(clipboards(), before, 'a refused request reached the service')

  assert.deepEqual(
    await r.worker.request('project.output', { spaceId: 'app', pageKey: key }),
    { ok: true, value: { lines: [], truncated: false } }
  )
  const outputs = () => r.requests().filter((request) => request.path.endsWith('/project/output')).length
  const beforeOutputs = outputs()
  for (const [label, input] of [
    ['none', { spaceId: 'app' }],
    ['null', { spaceId: 'app', pageKey: null }],
    ['empty', { spaceId: 'app', pageKey: '' }],
    ['wrong', { spaceId: 'app', pageKey: 'wrong-key' }]
  ] as const) {
    assert.deepEqual(
      await r.worker.request('project.output', input as never),
      NOT_FROM_PAGE_ANSWER,
      label
    )
  }
  assert.equal(outputs(), beforeOutputs, 'a refused request reached the service')
})

test('strict requests accept only ok and refuse missing, null, empty and wrong keys', async () => {
  const r = await ready()
  const key = await keyOf(r)
  const refused = { ok: false, error: NOT_FROM_PAGE }
  const cases: [string, unknown, unknown][] = [
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: key }, OK],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null }, refused],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: null }, refused],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: '' }, refused],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: 'wrong-key' }, refused],
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: '0'.repeat(64) }, refused],
    ['project.port', { spaceId: 'app', port: null, pageKey: key }, OK],
    ['project.port', { spaceId: 'app', port: null }, refused],
    ['project.port', { spaceId: 'app', port: null, pageKey: null }, refused],
    ['project.port', { spaceId: 'app', port: null, pageKey: '' }, refused],
    ['project.port', { spaceId: 'app', port: null, pageKey: 3 }, refused]
  ]
  for (const [name, input, expected] of cases) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, expected, `${name} ${withoutKey(input)}`)
  }
})

test('an unavailable page key passes soft requests and says why a strict one cannot run', async () => {
  const r = await ready({
    hostResults: { 'secrets.protection': { status: 'unavailable' } }
  })
  for (const input of [{ spaceId: 'app' }, { spaceId: 'app', pageKey: null }, { spaceId: 'app', pageKey: 'wrong' }]) {
    assert.deepEqual(
      await r.worker.request('clipboard.send', input as never),
      { ok: true, value: { bytes: 0 } },
      withoutKey(input)
    )
    assert.deepEqual(
      await r.worker.request('project.output', input as never),
      { ok: true, value: { lines: [], truncated: false } },
      withoutKey(input)
    )
  }
  for (const [name, input] of [
    ['project.run', { spaceId: 'app', op: 'stop', workspaceId: null, pageKey: '' }],
    ['project.port', { spaceId: 'app', port: null, pageKey: 'wrong' }],
    ['project.port', { spaceId: 'app', port: null }],
    // Before any other check of the input.
    ['project.run', { spaceId: 5, op: 'nothing' }],
    ['project.port', null]
  ] as const) {
    const answer = await r.worker.request(name as 'project.run', input as never)
    assert.deepEqual(answer, NEEDS_SECRETS_ANSWER, `${name} ${withoutKey(input)}`)
  }
})

test('a slow store holds requests at most 3 seconds, then counts unavailable', async () => {
  const releases: ((value: unknown) => void)[] = []
  const r = await startWorker({
    keyed: false,
    hostResults: {
      'secrets.protection': () => new Promise((resolve) => { releases.push(resolve) })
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
  for (const release of releases) release({ status: 'os-keyring' })
  await settle()
  assert.deepEqual(await softRequest, { ok: true, value: { bytes: 0 } })
  assert.deepEqual(await strictRequest, NEEDS_SECRETS_ANSWER)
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
    NEEDS_SECRETS_ANSWER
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
