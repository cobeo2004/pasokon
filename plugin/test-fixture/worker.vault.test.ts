// The stand-in's saved logins and keys. No assertion here prints a secret: one is looked at only
// as a boolean.

import { afterEach, assert, mountWorker, test, type TestWorker } from 'orca/testing'
import type { CredentialDraft, DraftFields, Result, StoredSecret } from '../src/protocol.ts'
import { fakeClock } from '../src/ui/testing/fake-clock.ts'
import type { KeylessWorker } from '../src/ui/testing/keyless-worker.ts'
import activate, { deactivate } from './worker.ts'
import { NEEDS_SECRETS } from './worker/page-key.ts'
import { withPageKey, withPanelIds, type Orca } from './worker/rig.ts'
import { VAULT_NAMES } from './vault-scenarios.ts'

let mounted: TestWorker | undefined
afterEach(() => mounted?.deactivate())

const NOT_YET = { ok: false, error: { code: 'not_supported', message: "This isn't here yet." } }
const codeOf = (answer: Result<unknown>) => (answer.ok ? 'ok' : answer.error.code)
const [ID, MADE_UP] = [/^[0-9a-f]{32}$/, /^(made-up-|MADEUP)/]

/** The stand-in with a scenario, or as it starts, and what a page does around a save. */
async function vault(scenario: string | null = 'vault-some') {
  const clock = fakeClock(1_000_000)
  let store!: Orca['secrets']
  mounted = await mountWorker({
    default: (orca) => {
      store = orca.secrets
      activate(withPageKey(withPanelIds(orca)), clock)
    },
    deactivate
  })
  const f = { w: mounted as KeylessWorker, clock, state: () => mounted!.request('state.get') }
  if (scenario) await f.w.request('fixture.set', { name: scenario })
  const secrets = () => f.w.host.data().secrets as Record<string, string | undefined>
  const list = async () => {
    const answer = await f.w.request('credential.list', {})
    assert.ok(answer.ok)
    return answer.value.credentials
  }
  const find = async (name: string) => (await list()).find((c) => c.name === name)!
  const fieldsOf = (id: string) => (JSON.parse(secrets()[`credential:${id}`]!) as StoredSecret).fields
  /** Writes a draft as a page does, and returns its id. */
  async function put(fields: DraftFields, key = 'draft:0') {
    const id = crypto.randomUUID().replaceAll('-', '')
    await store.set(key, JSON.stringify({ v: 1, id, at: f.clock.now(), fields }))
    return id
  }
  const save = (id: string | null, draft: CredentialDraft, secretsId: string | null) =>
    f.w.request('credential.save', { id, draft, secretsId })
  const remove = (id: string) => f.w.request('credential.delete', { id })
  const rev = async () => (await f.state()).vault!.rev
  return { ...f, store, secrets, list, find, fieldsOf, put, save, remove, rev }
}

const login = (over: Partial<CredentialDraft> = {}): CredentialDraft => ({
  name: 'New login',
  notes: '',
  workspaceId: null,
  policy: 'ask_per_session',
  what: { kind: 'login', allowedOrigins: ['https://Example.com:443'], username: 'someone', totp: false },
  ...over
})
const apiKey = (over: Partial<CredentialDraft> = {}): CredentialDraft =>
  login({ name: 'New key', what: { kind: 'api_key', allowedHosts: ['API.example.com'], header: 'Authorization', scheme: 'Bearer' }, ...over })
const bundle = (keys: string[], over: Partial<CredentialDraft> = {}): CredentialDraft =>
  login({ name: 'New settings', what: { kind: 'env_bundle', keys }, ...over })

test('with no vault nothing is here yet, approval, revoke and left over included', async () => {
  const f = await vault(null)
  for (const name of ['list', 'save', 'delete', 'answer', 'revoke', 'leftOver']) {
    const input = name === 'revoke' ? undefined : {}
    assert.deepEqual(await f.w.request(`credential.${name}` as 'credential.revoke', input as never), NOT_YET, name)
  }
  assert.equal((await f.state()).vault, null)
})

test('a draft that is not JSON is as none, and no answer quotes it', async () => {
  const f = await vault()
  await f.store.set('draft:0', 'made-up-not-json')
  const answer = await f.save(null, login(), '0'.repeat(32))
  assert.equal(codeOf(answer), 'draft_gone')
  assert.equal(JSON.stringify(answer).includes('made-up'), false)
})

test('a list is ordered by name, and what its secrets hold is made up', async () => {
  const f = await vault()
  const list = await f.list()
  const names = list.map((c) => c.name.toLowerCase())
  assert.deepEqual(names, [...names].sort())
  assert.ok(new Set(list.map((c) => c.what.kind)).size === 3 && list.every((c) => ID.test(c.id)))
  for (const c of list) {
    const { kind: _, ...fields } = f.fieldsOf(c.id)
    const values = Object.values(fields).flatMap((v) => (typeof v === 'string' ? [v] : Object.values(v ?? {})))
    assert.ok(values.length > 0 && values.every((v) => MADE_UP.test(v as string)), `${c.name} is made up`)
  }
})

test('the scenarios show what their names say', async () => {
  const f = await vault('vault-some')
  const some = await f.list()
  const focused = (await f.state()).focused!.id
  assert.ok(some.some((c) => c.workspace?.id === focused))
  assert.ok(some.some((c) => c.workspace === null))
  assert.ok(some.some((c) => c.workspace && c.workspace.id !== focused))
  assert.ok(some.some((c) => c.lastUsed) && some.some((c) => !c.lastUsed))
  assert.ok(some.some((c) => c.policy === 'auto_allow_workspace'))
  const counts: Record<string, number> = {}
  for (const name of VAULT_NAMES) {
    await f.w.request('fixture.set', { name })
    const answer = await f.w.request('credential.list', {})
    counts[name] = answer.ok ? answer.value.credentials.length : -1
    assert.equal((await f.state()).vault!.state === 'ok', answer.ok, name)
  }
  assert.deepEqual(counts, { 'vault-empty': 0, 'vault-some': 3, 'vault-starting': -1, 'vault-unavailable': -1, 'vault-markup': 2, 'vault-many': 200 })
  // A scenario that is left takes its secrets with it.
  await f.w.request('fixture.set', { name: 'vault-empty' })
  assert.equal(some.filter((c) => f.secrets()[`credential:${c.id}`] !== undefined).length, 0)
  await f.w.request('fixture.set', { name: 'vault-markup' })
  const markup = await f.list()
  assert.ok(markup.some((c) => c.notes.includes('<') && c.workspace?.name.includes('<')))
  assert.ok(markup.some((c) => c.what.kind === 'login' && c.what.allowedOrigins.some((o) => o.includes('<'))))
})

test('a list says why it cannot be read', async () => {
  const f = await vault('vault-starting')
  assert.equal(codeOf(await f.w.request('credential.list', {})), 'not_ready')
  await f.w.request('fixture.act', { do: 'vault', state: 'unavailable' })
  const answer = await f.w.request('credential.list', {})
  assert.equal(answer.ok ? '' : answer.error.message, NEEDS_SECRETS)
  await f.w.request('fixture.act', { do: 'vault', state: 'ok' })
  assert.ok((await f.w.request('credential.list', {})).ok)
})

test('a new credential takes its draft, writes its secret, and raises rev', async () => {
  const f = await vault('vault-empty')
  const before = await f.rev()
  const secretsId = await f.put({ kind: 'login', password: 'made-up-password', totpSecret: 'made up abcd efgh 2345 ==' }, 'draft:3')
  const posts = f.w.posts.length
  const answer = await f.save(null, login(), secretsId)
  assert.ok(answer.ok && ID.test(answer.value.id))
  assert.ok((await f.rev()) > before && f.w.posts.length > posts, 'rev rose and the Snapshot was posted')
  assert.equal(f.secrets()['draft:3'], undefined)
  const [saved] = await f.list()
  assert.deepEqual(saved!.what, { kind: 'login', allowedOrigins: ['https://example.com'], username: 'someone', totp: true })
  assert.equal(saved!.lastUsed, null)
  const fields = f.fieldsOf(saved!.id)
  assert.ok(fields.kind === 'login' && fields.password === 'made-up-password' && fields.totpSecret === 'MADEUPABCDEFGH2345')
})

test('what a save does not send is kept, and null takes the authenticator away', async () => {
  const f = await vault('vault-empty')
  const made = await f.save(null, login(), await f.put({ kind: 'login', password: 'made-up-one', totpSecret: 'MADEUPABCDEFGH23' }))
  assert.ok(made.ok)
  const { id } = made.value
  assert.ok((await f.save(id, login({ notes: 'for a test' }), null)).ok)
  let fields = f.fieldsOf(id)
  assert.ok(fields.kind === 'login' && fields.password === 'made-up-one' && fields.totpSecret !== null)
  assert.ok((await f.save(id, login(), await f.put({ kind: 'login', totpSecret: null }))).ok)
  fields = f.fieldsOf(id)
  assert.ok(fields.kind === 'login' && fields.password === 'made-up-one' && fields.totpSecret === null)
  assert.equal(((await f.find('New login')).what as { totp: boolean }).totp, false)
})

test('a key keeps its value, and settings keep the values of the names that stay', async () => {
  const f = await vault('vault-empty')
  const key = await f.save(null, apiKey(), await f.put({ kind: 'api_key', token: 'made-up-token' }))
  assert.ok(key.ok && (await f.save(key.value.id, apiKey({ notes: 'n' }), null)).ok)
  const fields = f.fieldsOf(key.value.id)
  assert.ok(fields.kind === 'api_key' && fields.token === 'made-up-token')
  assert.deepEqual((await f.find('New key')).what, { kind: 'api_key', allowedHosts: ['api.example.com'], header: 'Authorization', scheme: 'Bearer' })

  const values = { FIRST: 'made-up-first', SECOND: 'made-up-second' }
  const made = await f.save(null, bundle(['FIRST', 'SECOND']), await f.put({ kind: 'env_bundle', values }))
  assert.ok(made.ok)
  const third = await f.put({ kind: 'env_bundle', values: { THIRD: 'made-up-third' } })
  assert.ok((await f.save(made.value.id, bundle(['SECOND', 'THIRD']), third)).ok)
  const kept = f.fieldsOf(made.value.id)
  assert.ok(kept.kind === 'env_bundle')
  assert.deepEqual(Object.keys(kept.values).sort(), ['SECOND', 'THIRD'])
  assert.ok(kept.values.SECOND === 'made-up-second' && kept.values.THIRD === 'made-up-third')
})

test('a save is refused as the contract says, and changes nothing', async () => {
  const f = await vault('vault-empty')
  const password = { kind: 'login', password: 'made-up-password' } as const
  const made = await f.save(null, login(), await f.put(password))
  assert.ok(made.ok)
  const before = await f.rev()
  const refused = async (id: string | null, draft: CredentialDraft, fields: DraftFields | null) =>
    codeOf(await f.save(id, draft, fields ? await f.put(fields) : null))

  assert.equal(await refused('0'.repeat(32), login(), null), 'credential_not_found')
  assert.equal(await refused(made.value.id, apiKey({ name: 'New login' }), null), 'invalid_input', 'a kind cannot change')
  assert.equal(await refused(null, login({ name: 'new LOGIN' }), password), 'credential_name_taken')
  assert.equal(await refused(null, login({ name: 'New login', workspaceId: 'ws-docs' }), password), 'credential_name_taken')
  assert.equal(await refused(null, login({ name: 'Other', workspaceId: 'ws-nowhere' }), password), 'invalid_input')
  assert.equal(await refused(null, login({ name: 'Other', policy: 'auto_allow_workspace' }), password), 'invalid_input')
  assert.equal(await refused(null, login({ name: 'Other' }), null), 'invalid_input', 'a first save needs the password')
  assert.equal(await refused(null, bundle(['A', 'B']), { kind: 'env_bundle', values: { A: 'made-up-a' } }), 'invalid_input')
  assert.equal(await refused(null, bundle(['A']), { kind: 'env_bundle', values: { A: 'made-up-a', B: 'made-up-b' } }), 'invalid_input')
  assert.equal(await refused(null, login({ name: 'Other' }), { kind: 'api_key', token: 'made-up-t' }), 'invalid_input')
  assert.equal(codeOf(await f.save(null, login({ name: 'Other' }), '0'.repeat(32))), 'draft_gone')
  assert.equal(await f.rev(), before)
  assert.equal((await f.list()).length, 1)
  // The same name may stand in two workspaces, but not beside one for all.
  for (const workspaceId of ['ws-docs', 'ws-app']) {
    assert.equal(await refused(null, login({ name: 'Twice', workspaceId }), password), 'ok', workspaceId)
  }
  assert.equal(await refused(null, login({ name: 'Twice' }), password), 'credential_name_taken')
})

test('the 201st credential finds no room', async () => {
  const f = await vault('vault-many')
  const answer = await f.save(null, login(), await f.put({ kind: 'login', password: 'made-up-password' }))
  assert.equal(codeOf(answer), 'too_large')
  assert.equal(answer.ok ? '' : answer.error.message, 'There is no room for this. Delete a credential first.')
})

test('a refuse act turns down the next of the three requests', async () => {
  const f = await vault()
  const [first] = await f.list()
  for (const ask of [
    () => f.w.request('credential.list', {}),
    () => f.save(first!.id, login(), null),
    () => f.remove(first!.id)
  ]) {
    await f.w.request('fixture.act', { do: 'refuse', code: 'backend_failed', message: 'Refused for a test.' })
    assert.equal(codeOf((await ask()) as Result<unknown>), 'backend_failed')
  }
  assert.ok((await f.list()).some((c) => c.id === first!.id))
})

test('delete takes a credential and its secret, and acts say one was used or is gone', async () => {
  const f = await vault()
  const [first] = await f.list()
  assert.ok((await f.remove(first!.id)).ok)
  assert.equal(f.secrets()[`credential:${first!.id}`], undefined)
  assert.ok((await f.list()).every((c) => c.id !== first!.id))
  assert.equal(codeOf(await f.remove(first!.id)), 'credential_not_found')
  const unused = (await f.list()).find((c) => !c.lastUsed)!
  let before = await f.rev()
  assert.ok((await f.w.request('fixture.act', { do: 'credential_used', id: unused.id, target: 'https://example.com' })).ok)
  assert.deepEqual((await f.list()).find((c) => c.id === unused.id)!.lastUsed, { at: f.clock.now(), target: 'https://example.com' })
  assert.ok((await f.rev()) > before)
  before = await f.rev()
  assert.ok((await f.w.request('fixture.act', { do: 'credential_gone', id: unused.id })).ok)
  assert.ok((await f.list()).every((c) => c.id !== unused.id))
  assert.equal(f.secrets()[`credential:${unused.id}`], undefined)
  assert.ok((await f.rev()) > before)
  assert.equal(codeOf(await f.w.request('fixture.act', { do: 'credential_used', id: unused.id, target: 't' })), 'credential_not_found')
})
