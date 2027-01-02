// The stand-in answers the requests for saved logins and keys as pasokon's worker does today.

import { afterEach, assert, test } from 'orca/testing'
import { start, stopWorker } from './worker/rig.ts'

afterEach(stopWorker)

const NOT_YET = { ok: false, error: { code: 'not_supported', message: "This isn't here yet." } }

test('the six requests for credentials say that nothing is here yet, and the Snapshot has no vault', async () => {
  const f = await start()
  const names = ['list', 'save', 'delete', 'answer', 'revoke', 'leftOver']
  for (const name of names) {
    const input = name === 'revoke' ? undefined : {}
    assert.deepEqual(await f.w.request(`credential.${name}` as 'credential.revoke', input as never), NOT_YET, name)
  }
  assert.equal((await f.state()).vault, null)
})
