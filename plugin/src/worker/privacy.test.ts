import { afterEach, assert, test } from 'orca/testing'
import type { Failure, Result } from '../protocol.ts'
import { createFakeDaemon } from './testing/fake-daemon.ts'
import { startWorker, stopRig, waitHealth, type Rig } from './testing/rig.ts'
import { askingLease, daemonSnapshot, daemonSpace } from './testing/wire.ts'

const NOTE = 'NOTE-MARKER-1a2b3c'
const REASON = 'REASON-MARKER-4d5e6f'
const REMOTE = 'REMOTE-TOKEN-MARKER-7g8h9i'
const OPERATOR = 'OPERATOR-TOKEN-MARKER-0j1k2l'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

test('note, reason and token markers reach no log, error, or (tokens) post', async () => {
  const daemon = await createFakeDaemon({
    token: OPERATOR,
    snapshot: daemonSnapshot({
      spaces: [
        daemonSpace('app', {
          name: 'App',
          lease: askingLease({ reason: REASON, agent: { label: 'Claude' } })
        })
      ]
    })
  })
  const r = await startWorker({ daemon })
  rig = r
  await waitHealth(r)
  const errors: Failure[] = []
  const keep = (result: Result<unknown>) => {
    if (!result.ok) errors.push(result.error)
    return result
  }

  const first = await r.worker.request('state.get')
  assert.ok(JSON.stringify(first).includes(REASON), 'the reason reaches the UI through the Snapshot')

  keep(
    await r.worker.request('lease.handBack', {
      spaceId: 'app',
      epoch: 2,
      note: NOTE
    })
  )
  keep(
    await r.worker.request('space.create', {
      name: 'Remote',
      workspaceId: null,
      source: { kind: 'remote', url: 'https://box.example', token: REMOTE }
    })
  )
  daemon.override = () => ({ status: 409, json: { error: { code: 'stale_lease', message: 'Control moved.' } } })
  keep(await r.worker.request('lease.handBack', { spaceId: 'app', epoch: 2, note: NOTE }))
  daemon.override = null

  // A refused token must not come back in an error either.
  daemon.setToken('some-other-token')
  keep(await r.worker.request('space.run', { spaceId: 'app', op: 'stop' }))
  daemon.setToken(OPERATOR)

  const logs = r.worker.logs.join('\n')
  const posts = JSON.stringify(r.worker.posts)
  const failureText = JSON.stringify(errors)
  for (const marker of [NOTE, REASON, REMOTE, OPERATOR]) {
    assert.equal(logs.includes(marker), false, `log has ${marker}`)
    assert.equal(failureText.includes(marker), false, `error has ${marker}`)
  }
  for (const token of [REMOTE, OPERATOR]) {
    assert.equal(posts.includes(token), false, `post has ${token}`)
  }
  assert.equal(r.worker.refusals.length, 0)
})
