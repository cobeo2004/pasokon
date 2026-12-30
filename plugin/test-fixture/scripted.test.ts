import { afterEach, assert, mountWorker, test, type TestWorker } from 'orca/testing'
import activate, { deactivate } from './worker.ts'

let worker: TestWorker | undefined
afterEach(() => worker?.deactivate())

async function start(scenario = 'bot-suspended') {
  worker = await mountWorker({ default: (orca) => activate(orca), deactivate })
  const w = worker
  await w.request('fixture.set', { name: scenario })
  const bot = async () => (await w.request('state.get')).spaces[0]!
  const refuse = (code: 'space_limit_reached' | 'not_enough_memory' | 'backend_failed') =>
    w.request('fixture.act', { do: 'refuse', code, message: 'No.' })
  return { w, bot, refuse }
}

const create = { name: 'x', workspaceId: null, source: { kind: 'docker' } } as const

test('refuse turns down the next space.create or space.run, once, with what it was given', async () => {
  const f = await start()
  const no = { ok: false, error: { code: 'backend_failed', message: 'No.' } }
  await f.refuse('backend_failed')
  assert.deepEqual(await f.w.request('space.create', create), no)
  assert.ok((await f.w.request('space.create', create)).ok)
  await f.refuse('backend_failed')
  assert.deepEqual(await f.w.request('space.run', { spaceId: 'bot', op: 'resume' }), no)
  assert.equal((await f.bot()).status.kind, 'suspended')
  assert.ok((await f.w.request('space.run', { spaceId: 'bot', op: 'resume' })).ok)
})

test('a new scenario forgets a refusal that was waiting', async () => {
  const f = await start()
  await f.refuse('backend_failed')
  await f.w.request('fixture.set', { name: 'bot-suspended' })
  assert.ok((await f.w.request('space.create', create)).ok)
})

test('taking a paused computer starts it', async () => {
  const f = await start()
  const answer = await f.w.request('lease.take', { spaceId: 'bot' })
  assert.ok(answer.ok)
  assert.equal(answer.value.startError, undefined)
  assert.deepEqual([(await f.bot()).status.kind, (await f.bot()).lease.owner], ['running', 'human'])
})

test('a refused start still gives control, and says why', async () => {
  const f = await start()
  await f.refuse('not_enough_memory')
  const answer = await f.w.request('lease.take', { spaceId: 'bot' })
  assert.ok(answer.ok)
  assert.deepEqual(answer.value.startError, { code: 'not_enough_memory', message: 'No.' })
  assert.deepEqual([(await f.bot()).status.kind, (await f.bot()).lease.owner], ['suspended', 'human'])
})

test('at the limit a paused computer is taken but not started', async () => {
  const f = await start('paused-while-full')
  const answer = await f.w.request('lease.take', { spaceId: 'app' })
  assert.ok(answer.ok)
  assert.equal(answer.value.startError?.code, 'space_limit_reached')
})

test('logs sets what space.logs answers', async () => {
  const f = await start()
  await f.w.request('fixture.act', { do: 'logs', lines: ['one', '<b>two</b>'], truncated: true })
  assert.deepEqual(await f.w.request('space.logs', { spaceId: 'bot' }), {
    ok: true,
    value: { lines: ['one', '<b>two</b>'], truncated: true }
  })
})
