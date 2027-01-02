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

const NOT_YET = { ok: false, error: { code: 'not_supported', message: "This isn't here yet." } }
const NOT_FROM_PAGE = { ok: false, error: { code: 'not_from_page', message: 'Press it again in Pasokon.' } }
const NEEDS_SECRETS = {
  ok: false,
  error: {
    code: 'not_supported',
    message: "This needs Orca to keep secrets safely on this Mac, and it can't right now."
  }
}

const draft = {
  name: 'staging',
  notes: '',
  policy: 'ask_per_session',
  workspaceId: null,
  what: { kind: 'api_key', allowedHosts: ['api.example.com'], header: 'Authorization', scheme: 'Bearer' }
}
const STRICT = [
  ['credential.save', { id: null, draft, secretsId: null }],
  ['credential.delete', { id: 'c1' }],
  ['credential.answer', { approvalId: 'a1', answer: 'once' }],
  ['credential.leftOver', { workspaceId: 'ws', op: 'keep' }]
] as const
const ALL = [['credential.list', {}], ...STRICT, ['credential.revoke', undefined]] as const
const NO_KEYS = [['none', {}], ['empty', { pageKey: '' }], ['wrong', { pageKey: 'wrong-key' }]] as const

const ask = (r: Rig, name: string, input?: object) => r.worker.request(name as 'credential.revoke', input as never)

test('the six requests for credentials say that nothing is here yet, and ask the service nothing', async () => {
  const r = await ready()
  const before = r.requests().filter((request) => request.method !== 'GET').length
  for (const [name, input] of ALL) assert.deepEqual(await ask(r, name, input), NOT_YET, name)
  assert.equal(r.requests().filter((request) => request.method !== 'GET').length, before)
})

test('each strict one is refused with no, an empty and a wrong key; the list with a wrong one', async () => {
  const r = await ready({ keyed: false })
  for (const [name, input] of STRICT) {
    for (const [how, key] of NO_KEYS) {
      assert.deepEqual(await ask(r, name, { ...input, ...key }), NOT_FROM_PAGE, `${name}, key ${how}`)
    }
  }
  assert.deepEqual(await ask(r, 'credential.list', { pageKey: 'wrong-key' }), NOT_FROM_PAGE)
  assert.deepEqual(await ask(r, 'credential.revoke'), NOT_YET, 'revoke needs no key')
})

test('where Orca cannot encrypt, the list and revoke go on and the strict four say why not', async () => {
  const r = await ready({ keyed: false, hostResults: { 'secrets.protection': { status: 'unavailable' } } })
  assert.deepEqual(await ask(r, 'credential.list', { pageKey: null }), NOT_YET)
  assert.deepEqual(await ask(r, 'credential.revoke'), NOT_YET)
  for (const [name, input] of STRICT) {
    assert.deepEqual(await ask(r, name, { ...input, pageKey: '' }), NEEDS_SECRETS, name)
  }
})
