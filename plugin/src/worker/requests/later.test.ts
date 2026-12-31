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

test('viewer.close is ok and viewer.heartbeat answers the rev and gone', async () => {
  const r = await start()
  const snapshot = await r.worker.request('state.get')
  assert.deepEqual(await r.worker.request('viewer.heartbeat', {
    viewerId: null,
    lastSeq: 0,
    needKey: false
  }), { rev: snapshot.rev, viewer: 'gone' })
  assert.deepEqual(await r.worker.request('viewer.close', { viewerId: 'v1' }), {
    ok: true,
    value: null
  })
  const bad = await r.worker.request('viewer.close', { viewerId: 5 as unknown as string })
  assert.deepEqual(bad, {
    ok: false,
    error: { code: 'invalid_input', message: errorText('invalid_input') }
  })
})

test('every later request answers not_supported with its sentence, and no daemon work', async () => {
  const r = await start()
  const before = r.requests().length
  const cases: [string, unknown][] = [
    ['viewer.open', { spaceId: 'app', profile: 'tab', codecs: ['h264', 'jpeg'], takeOver: true }],
    ['viewer.setProfile', { viewerId: 'v1', profile: 'idle' }],
    [
      'viewer.input',
      {
        viewerId: 'v1',
        epoch: 1,
        events: [{ kind: 'key', key: 'a', code: 'KeyA', down: true, repeat: false, mods: [] }]
      }
    ],
    ['external.prepare', { spaceId: 'app' }],
    ['clipboard.send', { spaceId: 'app' }],
    ['clipboard.fetch', { spaceId: 'app' }],
    ['teleport.apps', { spaceId: 'app' }],
    ['teleport.plan', { spaceId: 'app', appId: 'browser' }],
    ['teleport.run', { spaceId: 'app', planId: 'plan-1', include: ['bookmarks'] }],
    ['space.logs', { spaceId: 'app' }]
  ]
  for (const [name, input] of cases) {
    const answer = await r.worker.request(name as 'viewer.open', input as never)
    assert.deepEqual(answer, { ok: false, error: NOT_YET }, name)
  }
  assert.equal(r.requests().length, before)
})

test('the later requests still check their input at the edge', async () => {
  const r = await start()
  const bad: [string, unknown][] = [
    ['viewer.open', { spaceId: 'app', profile: 'huge', codecs: ['h264'], takeOver: true }],
    ['viewer.open', { spaceId: 'app', profile: 'tab', codecs: [], takeOver: true }],
    ['viewer.open', { spaceId: 'app', profile: 'tab', codecs: ['png'], takeOver: true }],
    ['viewer.open', { spaceId: 'app', profile: 'tab', codecs: ['h264'], takeOver: 'yes' }],
    ['viewer.setProfile', { viewerId: 'v1', profile: 'huge' }],
    ['viewer.input', { viewerId: 'v1', epoch: -1, events: [] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: new Array(65).fill({ kind: 'move', x: 0, y: 0, mods: [] }) }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'move', x: 0, y: 0, mods: ['broken'] }] }],
    ['viewer.input', { viewerId: 'v1', epoch: 1, events: [{ kind: 'nope' }] }],
    ['external.prepare', { spaceId: '' }],
    ['clipboard.send', { spaceId: 1 }],
    ['clipboard.fetch', null],
    ['teleport.apps', {}],
    ['teleport.plan', { spaceId: 'app', appId: '' }],
    ['teleport.run', { spaceId: 'app', planId: 'p', include: [1] }],
    ['space.logs', { spaceId: '' }]
  ]
  for (const [name, input] of bad) {
    const answer = await r.worker.request(name as 'viewer.open', input as never)
    assert.deepEqual(
      answer,
      { ok: false, error: { code: 'invalid_input', message: errorText('invalid_input') } },
      name
    )
  }
})
