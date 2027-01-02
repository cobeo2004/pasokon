// The requests for saved logins and keys: nothing is behind them yet. No assertion here prints a key.

import { afterEach, assert, test } from 'orca/testing'
import { startWorker, stopRig, until, waitHealth, type Rig, type StartOptions } from '../testing/rig.ts'

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function ready(options: StartOptions = {}): Promise<Rig> {
  rig = await startWorker(options)
  await waitHealth(rig)
  return rig
}

test('every Snapshot says there are no saved credentials yet', async () => {
  const r = await ready()
  const posted = await until(
    () => r.worker.posts.filter((post) => post.event === 'state.changed').map((post) => post.payload as object),
    (posts) => posts.length > 0
  )
  for (const snapshot of [...posted, await r.worker.request('state.get')]) {
    assert.ok('vault' in snapshot && snapshot.vault === null)
  }
})
