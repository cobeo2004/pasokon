import { afterEach, assert, test } from 'orca/testing'
import { PAGE_KEY_SECRET } from '../../protocol.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'
import { GUARDED_REQUESTS, type GuardedName } from './page-guard.ts'

const NOT_FROM_PAGE_ANSWER = {
  ok: false,
  error: { code: 'not_from_page', message: 'Press it again in Pasokon.' }
}

const INPUTS: Record<GuardedName, Record<string, unknown>> = {
  'lease.take': { spaceId: 'app' },
  'lease.handBack': { spaceId: 'app', epoch: 1, note: 'note' },
  'viewer.open': { spaceId: 'app', profile: 'panel', codecs: ['jpeg'], takeOver: true },
  'external.prepare': { spaceId: 'app' },
  'clipboard.send': { spaceId: 'app' },
  'clipboard.fetch': { spaceId: 'app' },
  'space.run': { spaceId: 'app', op: 'delete' },
  'orphan.run': { runtimeId: 'r1', op: 'delete' },
  'project.run': { spaceId: 'app', op: 'stop', workspaceId: null },
  'project.port': { spaceId: 'app', port: null }
}

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function ready(): Promise<Rig> {
  rig = await startWorker()
  await waitHealth(rig)
  await until(
    () => rig!.host.data().secrets[PAGE_KEY_SECRET],
    (value) => typeof value === 'string'
  )
  return rig
}

test('every guarded request name refuses a wrong key before any service call', async () => {
  const r = await ready()
  for (const name of Object.keys(GUARDED_REQUESTS) as GuardedName[]) {
    const before = r.requests().length
    const input = { ...INPUTS[name], pageKey: 'wrong-key' }
    const answer = await r.worker.request(name as 'lease.take', input as never)
    assert.deepEqual(answer, NOT_FROM_PAGE_ANSWER, name)
    assert.equal(r.requests().length, before, `${name} sent a request`)
  }
})

test('lease.handBack with a wrong key sends nothing to the service', async () => {
  const r = await ready()
  const before = r.requests().filter((request) => request.path.endsWith('/hand-back')).length
  const answer = await r.worker.request('lease.handBack', {
    spaceId: 'app',
    epoch: 1,
    note: 'note',
    pageKey: 'wrong-key'
  })
  assert.deepEqual(answer, NOT_FROM_PAGE_ANSWER)
  assert.equal(
    r.requests().filter((request) => request.path.endsWith('/hand-back')).length,
    before
  )
})
