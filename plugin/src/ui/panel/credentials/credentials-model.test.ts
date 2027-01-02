// What the Credentials view shows: its states, its three groups, what each row says and which
// buttons are off.

import { assert, test } from 'orca/testing'
import { credential, envCredential, keyCredential } from '../../testing/credentials.ts'
import { credentialsModel, type CredentialsInput } from './credentials-model.ts'

/** 3 Jan 2027, 15:00, wherever the test runs. */
const NOW = new Date(2027, 0, 3, 15, 0).getTime()
const HERE = { id: 'ws-docs', name: 'docs', local: true }

const model = (over: Partial<CredentialsInput> = {}) =>
  credentialsModel({
    state: 'ok',
    list: [],
    refused: null,
    focused: HERE,
    lost: false,
    pending: new Set(),
    failed: new Map(),
    locale: 'en-AU',
    now: NOW,
    ...over
  })
const groups = (over: Partial<CredentialsInput>) => model(over).groups.map((group) => [group.title, group.rows.map((row) => row.name)])
const facts = (over: Parameters<typeof credential>[0] = {}) => model({ list: [credential(over)] }).groups[0]!.rows[0]!.facts

test('while the vault is starting, or the first list is on its way, it loads', () => {
  for (const over of [{ state: 'starting' as const }, { state: 'starting' as const, list: [credential()] }, { list: null }]) {
    const { note, groups, refused, add } = model(over)
    assert.deepEqual([note, groups.length, refused, add?.disabled], ['Loading…', 0, null, false])
  }
})

test('where Orca cannot store secrets, that is all it says, with no New credential', () => {
  const { note, groups, add, refused, retry } = model({ state: 'unavailable', list: [credential()], refused: 'No.' })
  assert.equal(note, "Orca can't store secrets safely on this Mac, so credentials are off.")
  assert.deepEqual([groups.length, add, refused, retry], [0, null, null, null])
})

test('a refused list shows its message and Try again', () => {
  const { note, refused, retry, groups, add } = model({ list: null, refused: 'pasokon didn’t answer.' })
  assert.deepEqual([note, refused, retry?.disabled, groups.length, add?.disabled], [null, 'pasokon didn’t answer.', false, 0, false])
})

test('a list refused after one had arrived keeps the rows under the message', () => {
  const { note, refused, retry, groups } = model({ list: [credential()], refused: 'No.' })
  assert.deepEqual([note, refused, retry?.disabled, groups.length], [null, 'No.', false, 1])
  assert.equal(model({ list: [], refused: 'No.' }).note, null)
})

test('none at all is said, and New credential is offered', () => {
  const { note, groups, add, retry } = model()
  assert.deepEqual([note, groups.length, add?.disabled, retry], ['No credentials yet.', 0, false, null])
})

const LIST = [
  credential({ id: 'a', name: 'a', workspace: { id: 'ws-app', name: 'app' } }),
  credential({ id: 'b', name: 'b', workspace: null }),
  credential({ id: 'c', name: 'c' }),
  credential({ id: 'd', name: 'd', workspace: null }),
  credential({ id: 'e', name: 'e', workspace: { id: 'ws-old', name: 'old' } })
]

test('this workspace, all workspaces and other workspaces, each in the order the list came', () => {
  assert.deepEqual(groups({ list: LIST }), [
    ['This workspace', ['c']],
    ['All workspaces', ['b', 'd']],
    ['Other workspaces', ['a', 'e']]
  ])
  assert.deepEqual(groups({ list: [LIST[1]!] }), [['All workspaces', ['b']]])
})

test('with no focused workspace, or one that is not local, none is this workspace', () => {
  for (const focused of [null, { ...HERE, local: false }]) {
    assert.deepEqual(groups({ list: LIST, focused }), [
      ['All workspaces', ['b', 'd']],
      ['Other workspaces', ['a', 'c', 'e']]
    ])
  }
})

test('a login says its kind, its first address and how many more, how it asks and its last use', () => {
  assert.deepEqual(facts(), ['Login · https://staging.example.com', 'Asks you once per session', 'Never used'])
  const what = {
    kind: 'login' as const,
    allowedOrigins: ['https://a.example', 'https://b.example', 'https://c.example'],
    username: 'made-up-user',
    totp: false
  }
  assert.equal(facts({ what })[0], 'Login · https://a.example and 2 more')
  assert.equal(facts({ policy: 'auto_allow_workspace' })[1], 'Used without asking')
})

test('an API key says its hosts, and test settings their number', () => {
  const row = (list: CredentialsInput['list']) => model({ list }).groups[0]!.rows[0]!.facts[0]
  assert.equal(row([keyCredential()]), 'API key · api.example.com and 1 more')
  assert.equal(row([envCredential()]), 'Test settings · 3 settings')
  assert.equal(row([envCredential({ what: { kind: 'env_bundle', keys: ['API_URL'] } })]), 'Test settings · 1 setting')
})

test('a credential of another workspace names it', () => {
  assert.equal(facts({ workspace: { id: 'ws-app', name: '<b>app</b>' } })[0], 'Login · <b>app</b> · https://staging.example.com')
})

test('the last use says the time today, and the date on another day', () => {
  const used = (at: number) => facts({ lastUsed: { at, target: 'https://staging.example.com' } })[2]
  assert.equal(used(new Date(2027, 0, 3, 10, 42).getTime()), 'Used at 10:42 am on https://staging.example.com')
  assert.equal(used(new Date(2027, 0, 2, 10, 42).getTime()), 'Used on 2 Jan, 10:42 am, on https://staging.example.com')
  assert.equal(used(new Date(2026, 0, 3, 10, 42).getTime()), 'Used on 3 Jan, 10:42 am, on https://staging.example.com')
})

test('Edit and Delete… carry the credential’s name', () => {
  const [row] = model({ list: [credential()] }).groups[0]!.rows
  assert.deepEqual([row!.edit, row!.remove], [
    { label: 'Edit Staging login', disabled: false },
    { label: 'Delete Staging login…', disabled: false }
  ])
})

test('without contact every button is off', () => {
  const { add, retry, groups } = model({ list: [credential()], refused: 'No.', lost: true })
  assert.deepEqual([add?.disabled, retry?.disabled, groups[0]!.rows[0]!.edit.disabled, groups[0]!.rows[0]!.remove.disabled], [true, true, true, true])
})

test('a delete on its way turns that row off, and a refused one says why in its row', () => {
  const list = [credential({ id: 'a' }), credential({ id: 'b' })]
  const [first, second] = model({ list, pending: new Set(['a']), failed: new Map([['b', 'No.']]) }).groups[0]!.rows
  assert.deepEqual([first!.edit.disabled, first!.remove.disabled, first!.refused], [true, true, null])
  assert.deepEqual([second!.edit.disabled, second!.remove.disabled, second!.refused], [false, false, 'No.'])
})
