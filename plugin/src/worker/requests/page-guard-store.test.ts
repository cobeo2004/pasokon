// What each kind of guarded request answers, with a wrong key, when the store is slow, failing or
// has lost the key since the start.

import { afterEach, assert, test } from 'orca/testing'
import { PAGE_KEY_SECRET } from '../../protocol.ts'
import { startWorker, stopRig, until, waitHealth, type Rig } from '../testing/rig.ts'

const NOT_FROM_PAGE = { ok: false, error: { code: 'not_from_page', message: 'Press it again in Pasokon.' } }
const NEEDS_SECRETS = {
  ok: false,
  error: {
    code: 'not_supported',
    message: "This needs Orca to keep secrets safely on this Mac, and it can't right now."
  }
}
const WENT_ON = { ok: true, value: { bytes: 0 } }

let rig: Rig | null = null
afterEach(async () => {
  await stopRig(rig)
  rig = null
})

async function ready() {
  const r = (rig = await startWorker({ keyed: false }))
  await waitHealth(r)
  await until(() => r.host.data().secrets[PAGE_KEY_SECRET], (value) => typeof value === 'string')
  const soft = () => r.worker.request('clipboard.send', { spaceId: 'app', pageKey: 'wrong-key' })
  const strict = () => r.worker.request('project.port', { spaceId: 'app', port: null, pageKey: 'wrong-key' })
  const calls = (method: 'secrets.get' | 'secrets.set') => r.host.callsOf(method).length
  return { r, soft, strict, calls }
}

const refuses = () => {
  throw new Error('vault refused')
}

test('a read slower than its 1 s: the strict one asks for another press, the soft one goes on', async () => {
  const { r, soft, strict, calls } = await ready()
  for (const [ask, expected] of [[strict, NOT_FROM_PAGE], [soft, WENT_ON]] as const) {
    let release: (answer: unknown) => void = () => {}
    r.host.respond('secrets.get', () => new Promise((resolve) => { release = resolve }))
    const before = calls('secrets.get')
    const answer = ask()
    await until(() => calls('secrets.get'), (count) => count > before)
    await r.clock.advance(1_000)
    release({ value: null }) // the test worker waits for the pending host call; this is too late to count
    assert.deepEqual(await answer, expected)
  }
})

test('a read that fails: the strict one says why it cannot run, the soft one goes on', async () => {
  const { r, soft, strict } = await ready()
  r.host.respond('secrets.get', refuses)
  assert.deepEqual(await strict(), NEEDS_SECRETS)
  assert.deepEqual(await soft(), WENT_ON)
})

test('a lost key is written again, and both ask for another press', async () => {
  const { r, soft, strict, calls } = await ready()
  r.host.respond('secrets.get', { value: null })
  for (const ask of [strict, soft]) {
    const before = calls('secrets.set')
    assert.deepEqual(await ask(), NOT_FROM_PAGE)
    assert.equal(calls('secrets.set'), before + 1)
  }
})

test('a lost key that cannot be written again counts as a store that fails', async () => {
  const { r, soft, strict } = await ready()
  r.host.respond('secrets.get', { value: null })
  r.host.respond('secrets.set', refuses)
  assert.deepEqual(await strict(), NEEDS_SECRETS)
  assert.deepEqual(await soft(), WENT_ON)
})
