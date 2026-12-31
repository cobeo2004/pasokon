import { afterEach, assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { startWorker, stopRig, waitHealth, type Rig } from '../testing/rig.ts'

const NOT_YET = { code: 'not_supported', message: "This isn't here yet." }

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

test('every later request answers not_supported with its sentence, and no daemon work', async () => {
  const r = await start()
  const before = r.requests().length
  const cases: [string, unknown][] = [
    ['external.prepare', { spaceId: 'app' }],
    ['clipboard.send', { spaceId: 'app' }],
    ['clipboard.fetch', { spaceId: 'app' }],
    ['teleport.apps', { spaceId: 'app' }],
    ['teleport.plan', { spaceId: 'app', appId: 'browser' }],
    ['teleport.run', { spaceId: 'app', planId: 'plan-1', include: ['bookmarks'] }],
    ['space.logs', { spaceId: 'app' }]
  ]
  for (const [name, input] of cases) {
    const answer = await r.worker.request(name as 'space.logs', input as never)
    assert.deepEqual(answer, { ok: false, error: NOT_YET }, name)
  }
  assert.equal(r.requests().length, before)
})

test('the later requests still check their input at the edge', async () => {
  const r = await start()
  const bad: [string, unknown][] = [
    ['external.prepare', { spaceId: '' }],
    ['clipboard.send', { spaceId: 1 }],
    ['clipboard.fetch', null],
    ['teleport.apps', {}],
    ['teleport.plan', { spaceId: 'app', appId: '' }],
    ['teleport.run', { spaceId: 'app', planId: 'p', include: [1] }],
    ['space.logs', { spaceId: '' }]
  ]
  for (const [name, input] of bad) {
    const answer = await r.worker.request(name as 'space.logs', input as never)
    assert.deepEqual(
      answer,
      { ok: false, error: { code: 'invalid_input', message: errorText('invalid_input') } },
      name
    )
  }
})
