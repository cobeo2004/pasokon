import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { startWorker, stopRig, waitHealth, type Rig } from '../testing/rig.ts'
import { createFakeDaemon } from '../testing/fake-daemon.ts'
import { agentLease, daemonSnapshot, daemonSpace, humanLease } from '../testing/wire.ts'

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

test('lease.take posts an empty body, answers the lease, and maps startError through the table', async () => {
  const daemon = await createFakeDaemon({
    snapshot: daemonSnapshot({ spaces: [daemonSpace('app/1')] })
  })
  const r = await start({ daemon })
  daemon.override = (request) =>
    request.path === '/v1/operator/spaces/app%2F1/take'
      ? {
          json: {
            lease: humanLease({ epoch: 2, since: 123 }),
            saved: true,
            startError: { code: 'file_too_large', message: 'The start was too big.' }
          }
        }
      : undefined
  const taken = await r.worker.request('lease.take', { spaceId: 'app/1' })
  assert.deepEqual(taken, {
    ok: true,
    value: {
      lease: humanLease({ epoch: 2, since: 123 }),
      startError: { code: 'too_large', message: 'The start was too big.' }
    }
  })
  const request = r.requests().find((candidate) => candidate.path.endsWith('/take'))
  assert.equal(request?.path, '/v1/operator/spaces/app%2F1/take')
  assert.deepEqual(request?.body, {})
  assert.equal('saved' in ((taken.ok && taken.value) || {}), false)

  daemon.override = () => ({ json: { lease: agentLease(), saved: false } })
  const plain = await r.worker.request('lease.take', { spaceId: 'app' })
  assert.deepEqual(plain, { ok: true, value: { lease: agentLease() } })
})

test('lease.handBack sends the epoch and note, and refuses a note over 2000 characters locally', async () => {
  const r = await start()
  const back = await r.worker.request('lease.handBack', { spaceId: 'app', epoch: 4, note: 'Done' })
  assert.deepEqual(back, { ok: true, value: { lease: agentLease() } })
  const request = r.requests().find((candidate) => candidate.path.endsWith('/hand-back'))
  assert.equal(request?.path, '/v1/operator/spaces/app/hand-back')
  assert.deepEqual(request?.body, { epoch: 4, note: 'Done' })

  const before = r.requests().length
  const long = await r.worker.request('lease.handBack', {
    spaceId: 'app',
    epoch: 4,
    note: 'x'.repeat(2001)
  })
  assert.deepEqual(long, {
    ok: false,
    error: { code: 'invalid_input', message: errorText('invalid_input') }
  })
  assert.equal(r.requests().length, before)

  const emojiOk = '😀'.repeat(2000)
  const allowed = await r.worker.request('lease.handBack', {
    spaceId: 'app',
    epoch: 4,
    note: emojiOk
  })
  assert.ok(allowed.ok, '2000 characters counts code points like the daemon')
  const tooMany = await r.worker.request('lease.handBack', {
    spaceId: 'app',
    epoch: 4,
    note: '😀'.repeat(2001)
  })
  assert.equal(!tooMany.ok && tooMany.error.code, 'invalid_input')

  for (const bad of [
    { spaceId: '', epoch: 1, note: '' },
    { spaceId: 'app', epoch: -1, note: '' },
    { spaceId: 'app', epoch: 1.5, note: '' },
    { spaceId: 'app', epoch: '1' as unknown as number, note: '' },
    { spaceId: 'app', epoch: 1, note: 5 as unknown as string }
  ]) {
    const answer = await r.worker.request('lease.handBack', bad)
    assert.equal(!answer.ok && answer.error.code, 'invalid_input')
  }
})

test('lease requests answer not_ready at once when the daemon is not ready', async () => {
  const r = await startWorker({ spawnBehavior: { kind: 'silent' } })
  rig = r
  const take = await r.worker.request('lease.take', { spaceId: 'app' })
  assert.deepEqual(take, {
    ok: false,
    error: { code: 'not_ready', message: errorText('not_ready') }
  })
  const back = await r.worker.request('lease.handBack', { spaceId: 'app', epoch: 1, note: '' })
  assert.deepEqual(back, {
    ok: false,
    error: { code: 'not_ready', message: errorText('not_ready') }
  })
  assert.equal(r.requests().length, 0)
})
