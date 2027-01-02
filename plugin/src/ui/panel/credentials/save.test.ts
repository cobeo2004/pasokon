// Sending a save: the draft it writes, what each answer does to it, the one repeat after
// `draft_gone`, and a new credential that the first try had already saved. Every value is made up.

import { assert, test } from 'orca/testing'
import { DRAFT_SECRETS, type Credential, type CredentialDraft, type DraftFields, type Result } from '../../../protocol.ts'
import { credential, keyCredential } from '../../testing/credentials.ts'
import { vaultStore } from '../../testing/vault-store.ts'
import { createVaultSecrets } from '../../view/surface/vault-secrets.ts'
import { saveCredential } from './save.ts'

const DRAFT: CredentialDraft = {
  name: 'Staging login',
  notes: '',
  policy: 'ask_per_session',
  workspaceId: 'ws-docs',
  what: { kind: 'login', allowedOrigins: ['HTTPS://Staging.Example.com:443'], username: 'made-up-user', totp: false }
}
const FIELDS: DraftFields = { kind: 'login', password: 'made-up-password' }
const ok = { ok: true as const, value: { id: 'c1' } }
const no = (code: string, message: string) => ({ ok: false as const, error: { code, message } }) as Result<{ id: string }>
const gone = no('draft_gone', 'Try again in a moment.')
const taken = no('credential_name_taken', 'Another credential already has that name.')

type Given = {
  answers?: (Result<{ id: string }> | Error)[]
  list?: readonly Credential[] | null
  id?: string | null
  draft?: CredentialDraft
  fields?: DraftFields | null
  left?: () => boolean
  unsure?: boolean
}

async function save({ answers = [ok], list = [], id = null, draft = DRAFT, fields = FIELDS, left = () => false, unsure }: Given = {}, store = vaultStore()) {
  const sent: any[] = []
  let lists = 0
  let made = 0
  const vault = createVaultSecrets(store, () => 1_000_000, (bytes) => void bytes.fill(++made))
  const outcome = await saveCredential(
    {
      request: (async (name: string, input: unknown) => {
        sent.push([name, input])
        const answer = answers.shift()!
        if (answer instanceof Error) throw answer
        return answer
      }) as never,
      vault,
      list: async () => (lists++, list)
    },
    { id, draft, fields: () => fields, unsure },
    left
  )
  const drafts = () => DRAFT_SECRETS.filter((key) => store.kept.has(key)).length
  return { outcome, sent, store, drafts, lists: () => lists }
}

test('a save writes the changed secrets to a draft and sends its id; the worker takes the draft out', async () => {
  const { outcome, sent, store, drafts } = await save()
  assert.deepEqual(outcome, { kind: 'saved' })
  const held = JSON.parse(store.kept.get('draft:0')!)
  assert.deepEqual(sent, [['credential.save', { id: null, draft: DRAFT, secretsId: held.id }]])
  assert.equal(held.fields.password === 'made-up-password', true)
  assert.equal(drafts(), 1)
})

test('with no secret changed there is no draft', async () => {
  const { sent, store } = await save({ id: 'c1', fields: null })
  assert.equal(sent[0][1].secretsId, null)
  assert.deepEqual(store.log, [])
})

test('a refused save takes its draft out and keeps the worker’s words', async () => {
  const { outcome, drafts } = await save({ answers: [no('too_large', 'There is no room for this. Delete a credential first.')] })
  assert.deepEqual([outcome.kind, 'message' in outcome && outcome.message], ['failed', 'There is no room for this. Delete a credential first.'])
  assert.equal(drafts(), 0)
})

test('a save that is not answered takes its draft out and says it may not be saved', async () => {
  const { outcome, drafts } = await save({ answers: [new Error('gone')] })
  assert.deepEqual(outcome, { kind: 'failed', message: "pasokon didn't answer, so this may not be saved. Save again to be sure.", unanswered: true })
  assert.equal(drafts(), 0)
})

test('with no draft free nothing is sent', async () => {
  const store = vaultStore()
  for (const key of DRAFT_SECRETS) store.kept.set(key, JSON.stringify({ v: 1, id: 'other', at: 1_000_000, fields: FIELDS }))
  const { outcome, sent } = await save({}, store)
  assert.deepEqual(outcome, { kind: 'failed', message: 'Try again in a moment.' })
  assert.equal(sent.length, 0)
})

test('a store that fails saves nothing', async () => {
  const store = vaultStore()
  store.fail('write')
  const { outcome, sent } = await save({}, store)
  assert.deepEqual(outcome, { kind: 'failed', message: "Orca couldn't store that. Nothing was saved." })
  assert.equal(sent.length, 0)
})

test('after draft_gone a new draft is written and the save repeated once', async () => {
  const { outcome, sent, store } = await save({ answers: [gone, ok] })
  assert.deepEqual(outcome, { kind: 'saved' })
  assert.equal(sent.length, 2)
  assert.equal(sent[0][1].secretsId !== sent[1][1].secretsId, true)
  assert.equal(store.log.filter((line) => line.startsWith('write')).length, 2)
})

test('a second draft_gone shows its message', async () => {
  const { outcome, sent, drafts } = await save({ answers: [gone, gone] })
  assert.deepEqual([outcome.kind, 'message' in outcome && outcome.message, sent.length], ['failed', 'Try again in a moment.', 2])
  assert.equal(drafts(), 0)
})

test('a form that was left before the request went sends nothing', async () => {
  const { outcome, sent, drafts } = await save({ left: () => true })
  assert.deepEqual([outcome, sent.length, drafts()], [{ kind: 'left' }, 0, 0])
})

test('a form that was left is not saved again after draft_gone', async () => {
  let asked = 0
  const { sent } = await save({ answers: [gone, ok], left: () => ++asked > 1 })
  assert.equal(sent.length, 1)
})

const SAVED = credential()

test('a repeat that finds the name taken by this very credential saves what is typed into it', async () => {
  const { outcome, lists, sent, store } = await save({ answers: [gone, taken, ok], list: [keyCredential(), SAVED] })
  assert.deepEqual([outcome, lists(), sent.map((call) => call[1].id)], [{ kind: 'saved' }, 1, [null, null, SAVED.id]])
  assert.equal(JSON.parse(store.kept.get('draft:0')!).id === sent[2][1].secretsId, true)
  const hosts = { ...DRAFT, name: 'Payments key', what: { kind: 'api_key' as const, allowedHosts: ['API.example.com:443', 'api.example.com:8443'], header: 'Authorization', scheme: 'Bearer' } }
  assert.equal((await save({ answers: [gone, taken, ok], draft: hosts, list: [keyCredential()] })).outcome.kind, 'saved')
})

test('it is the refusal when any of name, kind, scope, policy, notes or addresses differs, or there is no list', async () => {
  const other: Record<string, readonly Credential[] | null> = {
    name: [credential({ name: 'staging login' })],
    kind: [keyCredential({ name: 'Staging login' })],
    scope: [credential({ workspace: null })],
    policy: [credential({ policy: 'auto_allow_workspace' })],
    notes: [credential({ notes: 'made-up note' })],
    addresses: [credential({ what: { kind: 'login', allowedOrigins: ['https://other.example.com'], username: 'made-up-user', totp: false } })],
    username: [credential({ what: { kind: 'login', allowedOrigins: ['https://staging.example.com'], username: 'made-up-other', totp: false } })],
    authenticator: [credential({ what: { kind: 'login', allowedOrigins: ['https://staging.example.com'], username: 'made-up-user', totp: true } })],
    'no list': null,
    empty: []
  }
  for (const [differs, list] of Object.entries(other)) {
    const { outcome } = await save({ answers: [gone, taken], list })
    assert.deepEqual([outcome.kind, 'message' in outcome && outcome.message], ['failed', 'Another credential already has that name.'], differs)
  }
})

test('the first name taken is this one after a save that was not answered', async () => {
  const { outcome, sent } = await save({ answers: [taken, ok], list: [SAVED], unsure: true })
  assert.deepEqual([outcome.kind, sent.map((call) => call[1].id)], ['saved', [null, SAVED.id]])
  assert.equal((await save({ answers: [taken, taken], list: [SAVED], unsure: true })).outcome.kind, 'failed')
})

test('the first name taken is always shown, and so is any for a change of a saved one', async () => {
  for (const given of [{ answers: [taken] }, { answers: [gone, taken], id: 'c9' }]) {
    const { outcome, lists } = await save({ ...given, list: [SAVED] })
    assert.deepEqual([outcome.kind, lists()], ['failed', 0])
  }
})
