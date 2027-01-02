// The credential form's checks of its secrets and settings, and the first wrong field. The model is
// told about a secret, never the secret. Every value here is made up.

import { assert, test } from 'orca/testing'
import { errors, form, HAS, one, row } from '../../testing/credential-form.ts'
import { firstBad, NO_SECRET, type CredentialForm } from './form-model.ts'
import { totpForm, withoutSpaces } from './totp.ts'

const settings = (rows: CredentialForm['settings'], over: Partial<CredentialForm> = {}) =>
  errors({ kind: 'env_bundle', settings: rows, ...over })

test('a first save needs the password or the key; a change of a saved one does not', () => {
  assert.equal(one({ password: NO_SECRET }, 'password'), 'Enter the password.')
  assert.equal(one({ kind: 'api_key', token: NO_SECRET }, 'token'), 'Enter the key.')
  assert.equal(one({ password: NO_SECRET, editing: true }, 'password'), null)
  assert.equal(one({ kind: 'api_key', token: NO_SECRET, editing: true }, 'token'), null)
})

test('the authenticator secret may be missing, and is otherwise base32 of 16 to 128 characters', () => {
  assert.equal(one({ totp: { ...HAS, form: 'otpauth' } }, 'totp'), 'Enter only the secret, not the whole otpauth address.')
  assert.equal(one({ totp: { ...HAS, form: 'wrong' } }, 'totp'), "That isn't an authenticator secret.")
  assert.equal(one({ totp: { ...NO_SECRET, form: 'wrong' } }, 'totp'), null)
  const forms = (texts: string[]) => texts.map(totpForm)
  assert.deepEqual(forms(['MADEUPSECRETAAAA', 'made upse cret aaaa', 'A'.repeat(128), 'MADEUPSECRETAAAA====']), Array(4).fill('right'))
  assert.deepEqual(forms(['MADEUPSECRETAAA', 'M A D E U P S E C R E T A A A', 'A'.repeat(129), 'MADEUPSECRETAAA1', 'MADE=UPSECRETAAA']), Array(5).fill('wrong'))
  // The = at the end is padding, which is not stored and so does not count.
  assert.deepEqual(forms(['MADEUPSECRETAA==', 'MADEUPSECRETAAA=', `${'A'.repeat(128)}====`]), ['wrong', 'wrong', 'right'])
  assert.deepEqual(forms(['otpauth://totp/made-up', ' OTPAUTH://x']), ['otpauth', 'otpauth'])
  assert.equal(withoutSpaces(' MADE UPSE\tCRET '), 'MADEUPSECRET')
})

test('test settings: at least one, and a blank row of a new one counts for nothing', () => {
  const blank = row('', NO_SECRET)
  assert.deepEqual(settings([]), { settings: 'Add at least one setting.' })
  assert.deepEqual(settings([blank, blank]), { settings: 'Add at least one setting.' })
  assert.deepEqual(settings([row('A'), blank]), {})
  assert.deepEqual(settings([row('A'), blank], { editing: true }).rows?.length, 2)
})

test('a setting’s name is letters, numbers and underscores, each once', () => {
  const words = 'Use letters, numbers and underscores, and each name once.'
  for (const bad of ['', '9A', 'A-B', 'A B', 'n'.repeat(129)]) {
    assert.deepEqual(settings([row(bad)]).rows, [{ name: words }], bad)
  }
  for (const good of ['A', '_a9', ' spaced ', 'n'.repeat(128)]) assert.deepEqual(settings([row(good)]), {}, good)
  assert.deepEqual(settings([row('A'), row('a'), row('A ')]).rows, [{}, {}, { name: words }])
})

test('a new or renamed setting needs a value, a saved one keeps its own', () => {
  assert.deepEqual(settings([row('A', NO_SECRET)]).rows, [{ value: 'Enter a value.' }])
  assert.deepEqual(settings([row('A', NO_SECRET, true)], { editing: true }), {})
})

test('at most 50 settings', () => {
  const rows = (n: number) => Array.from({ length: n }, (_, i) => row(`A${i}`))
  assert.deepEqual(settings(rows(50)), {})
  assert.deepEqual(settings(rows(51)), { settings: 'Use at most 50.' })
})

test('the secrets together are at most 32 KiB, counted as the JSON text that is stored', () => {
  const words = 'That is too much to store in one credential.'
  const sized = (bytes: number) => ({ has: true, bytes })
  const totp = (bytes: number) => ({ ...sized(bytes), form: 'right' as const })
  const total = (over: Partial<CredentialForm>) => one(over, 'total')
  // {"kind":"api_key","token":…} is 27 bytes besides the value.
  assert.equal(total({ kind: 'api_key', token: sized(32_741) }), null)
  assert.equal(total({ kind: 'api_key', token: sized(32_742) }), words)
  // {"kind":"login","password":…,"totpSecret":…} is 42.
  assert.equal(total({ password: sized(32_626), totp: totp(100) }), null)
  assert.equal(total({ password: sized(32_627), totp: totp(100) }), words)
  // Without one, a first save stores "totpSecret":null.
  assert.equal(total({ password: sized(32_722) }), null)
  assert.equal(total({ password: sized(32_723) }), words)
  // {"kind":"env_bundle","values":{"A":…,"B":…}} is 42.
  const env = (bytes: number) => total({ kind: 'env_bundle', settings: [row('A', sized(100)), row('B', sized(bytes))] })
  assert.equal(env(32_626), null)
  assert.equal(env(32_627), words)
  // Only the kind's own fields count.
  assert.equal(total({ kind: 'api_key', password: sized(40_000) }), null)
})

test('the first wrong field is the first on the page', () => {
  const first = (over: Partial<CredentialForm>) => firstBad(errors(over), form(over))
  assert.equal(first({ name: '', password: NO_SECRET }), 'name')
  assert.equal(first({ addresses: '', password: NO_SECRET }), 'addresses')
  assert.equal(first({ username: 'u'.repeat(257), password: NO_SECRET }), 'username')
  assert.equal(first({ password: NO_SECRET, totp: { ...HAS, form: 'wrong' }, notes: 'n'.repeat(1001) }), 'password')
  assert.equal(first({ kind: 'api_key', hosts: '', header: '', scheme: 'a b', token: NO_SECRET }), 'hosts')
  assert.equal(first({ kind: 'api_key', header: '', scheme: 'a b', token: NO_SECRET }), 'header')
  assert.equal(first({ notes: 'n'.repeat(1001) }), 'notes')
  assert.equal(first({ kind: 'env_bundle', settings: [] }), 'add')
  assert.equal(first({ kind: 'env_bundle', settings: [row('A'), row('B', NO_SECRET)] }), 'value-1')
  assert.equal(first({ kind: 'env_bundle', settings: [row('A'), row('A', NO_SECRET)] }), 'name-1')
  assert.equal(first({ kind: 'env_bundle', settings: Array.from({ length: 51 }, (_, i) => row(`A${i}`)) }), 'name-50')
  // Too much altogether: the first secret field that holds something.
  const big = { has: true, bytes: 40_000 }
  assert.equal(first({ password: big }), 'password')
  assert.equal(first({ editing: true, password: NO_SECRET, totp: { ...big, form: 'right' } }), 'totp')
  assert.equal(first({ kind: 'env_bundle', editing: true, settings: [row('A', NO_SECRET, true), row('B', big)] }), 'value-1')
})

test('no message holds anything typed in any field', () => {
  const typed = (field: string) => `made-up-typed-${field}<>`
  const over: Partial<CredentialForm> = {
    name: typed('name'),
    notes: typed('notes').repeat(60),
    username: typed('username'),
    addresses: `${typed('address')}\nhttps://user:${typed('password')}@example.com`,
    hosts: `${typed('host')}/?token=${typed('token')}`,
    header: typed('header'),
    scheme: `${typed('scheme')} x`,
    totp: { ...HAS, form: 'wrong' },
    settings: [row(typed('setting'), NO_SECRET)]
  }
  for (const kind of ['login', 'api_key', 'env_bundle'] as const) {
    const said = JSON.stringify(errors({ ...over, kind }))
    assert.equal(said.includes('made-up'), false, kind)
    assert.ok(said.length > 2, kind)
  }
})
