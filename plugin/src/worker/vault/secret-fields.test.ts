// Saved secrets, drafts and the merge rules of section 6.

import { assert, test } from 'orca/testing'
import type { DraftFields, SecretFields } from '../../vault-protocol.ts'
import {
  mergeSecret, parseDraft, parseStoredSecret, secretFieldsBytes,
  storedSecretBytes, storedSecretText, validToken
} from './secret-fields.ts'

const secretText = (fields: SecretFields): string => JSON.stringify({ v: 1, fields })
const draftText = (fields: unknown, extra: Record<string, unknown> = {}): string =>
  JSON.stringify({ v: 1, id: 'c'.repeat(32), at: 100, fields, ...extra })

test('parseStoredSecret reads only complete, valid StoredSecret JSON', () => {
  const login: SecretFields = { kind: 'login', password: 'pw', totpSecret: null }
  assert.deepEqual(parseStoredSecret(secretText(login)), login)
  const totp: SecretFields = { kind: 'login', password: 'pw', totpSecret: 'A'.repeat(16) }
  assert.deepEqual(parseStoredSecret(secretText(totp)), totp)
  const api: SecretFields = { kind: 'api_key', token: 'a b' }
  assert.deepEqual(parseStoredSecret(secretText(api)), api)
  const env: SecretFields = { kind: 'env_bundle', values: { ['__proto__']: 'x', constructor: 'y' } }
  assert.deepEqual(parseStoredSecret(secretText(env)), env)
  assert.equal(parseStoredSecret(null), null)
  for (const text of [
    '{', '[]', '{"v":2,"fields":{"kind":"api_key","token":"a"}}',
    JSON.stringify({ v: 1, fields: { kind: 'login', password: '' } }),
    JSON.stringify({ v: 1, fields: { kind: 'login', password: 'pw', totpSecret: 'bad' } }),
    JSON.stringify({ v: 1, fields: { kind: 'login', password: 'pw', totpSecret: null, x: 1 } }),
    JSON.stringify({ v: 1, fields: { kind: 'api_key', token: ' a' } }),
    JSON.stringify({ v: 1, fields: { kind: 'api_key', token: 'a ' } }),
    JSON.stringify({ v: 1, fields: { kind: 'env_bundle', values: { A: '' } } }),
    JSON.stringify({ v: 1, fields: { kind: 'env_bundle', values: { A: 'x\u0000' } } }),
    JSON.stringify({ v: 1, fields: { kind: 'env_bundle', values: { A: 5 } } }),
    JSON.stringify({ v: 1, fields: { kind: 'other' } }),
    JSON.stringify({ v: 1, fields: { kind: 'api_key', token: 'a' }, extra: 1 })
  ]) {
    assert.equal(parseStoredSecret(text), null, text)
  }
})

test('parseDraft never matches malformed, wrong-version or unknown-key drafts', () => {
  const fields: DraftFields = { kind: 'login', password: 'pw', totpSecret: null }
  const parsed = parseDraft(draftText(fields))
  assert.ok(parsed !== null, 'valid draft parses')
  assert.deepEqual(parsed?.fields, fields)
  assert.equal(parseDraft(draftText({ kind: 'login' }))?.fields.kind, 'login')
  assert.equal(parseDraft(draftText({ kind: 'api_key', token: 't' }))?.fields.kind, 'api_key')
  assert.equal(parseDraft(draftText({ kind: 'env_bundle', values: {} }))?.fields.kind, 'env_bundle')
  for (const text of [
    null, undefined, 5, '{', '[]',
    draftText(fields, { v: 2 }),
    draftText(fields, { id: 'c1' }),
    draftText(fields, { at: 'soon' }),
    draftText({ kind: 'login', password: 5 }),
    draftText({ kind: 'login', totpSecret: 5 }),
    draftText({ kind: 'login', extra: 1 }),
    draftText({ kind: 'api_key', token: 1 }),
    draftText({ kind: 'api_key', extra: 1 }),
    draftText({ kind: 'env_bundle' }),
    draftText({ kind: 'env_bundle', values: { A: 1 } }),
    draftText({ kind: 'bogus' }),
    JSON.stringify({ v: 1, id: 'c'.repeat(32), at: 1, fields, extra: 1 })
  ]) {
    assert.equal(parseDraft(text), null, String(text))
  }
})

test('login merge keeps absent fields, takes totp away with null and validates the rest', () => {
  const saved: SecretFields = { kind: 'login', password: 'pw', totpSecret: 'A'.repeat(16) }
  const keep = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'login' }, saved })
  assert.ok(keep.ok)
  if (keep.ok) {
    assert.deepEqual(keep.fields, saved)
    assert.equal(keep.changed, false)
  }
  const away = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'login', totpSecret: null }, saved })
  assert.ok(away.ok)
  if (away.ok) assert.equal(away.fields.kind === 'login' ? away.fields.totpSecret : 'x', null)
  const newPassword = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'login', password: 'new' }, saved })
  assert.ok(newPassword.ok)
  if (newPassword.ok) assert.equal(newPassword.changed, true)
  const fromNothing = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'login', password: 'new' }, saved: null })
  assert.ok(fromNothing.ok)
  if (fromNothing.ok) assert.deepEqual(fromNothing.fields, { kind: 'login', password: 'new', totpSecret: null })

  const missing = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'login' }, saved: null })
  assert.equal(missing.ok, false)
  if (!missing.ok) assert.ok(missing.error.message.includes('password'))
  for (const password of ['', 'a\u0000b']) {
    const answer = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'login', password }, saved: null })
    assert.equal(answer.ok, false)
    if (!answer.ok) assert.ok(answer.error.message.includes('password'))
  }
  const mismatch = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'api_key', token: 't' }, saved: null })
  assert.equal(mismatch.ok, false)
  if (!mismatch.ok) assert.ok(mismatch.error.message.includes('fields.kind'))
})

test('totpSecret refuses otpauth, cleans base32 and honours its length and alphabet', () => {
  const otp = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'login', password: 'p', totpSecret: 'OTPAUTH://totp/x' }, saved: null })
  assert.equal(otp.ok, false)
  if (!otp.ok) {
    assert.equal(otp.error.code, 'invalid_input')
    assert.equal(otp.error.message, 'Paste the secret itself, not the otpauth:// address.')
  }
  const good = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'login', password: 'p', totpSecret: ' abcd efgh ijkl mnop == ' }, saved: null })
  assert.ok(good.ok)
  if (good.ok) assert.equal(good.fields.kind === 'login' ? good.fields.totpSecret : '', 'ABCDEFGHIJKLMNOP')
  const good2 = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'login', password: 'p', totpSecret: 'abcd efgh ijkl mnop==' }, saved: null })
  assert.ok(good2.ok)
  if (good2.ok) assert.equal(good2.fields.kind === 'login' ? good2.fields.totpSecret : '', 'ABCDEFGHIJKLMNOP')
  for (const value of ['A'.repeat(15), 'A'.repeat(129), 'A'.repeat(16) + '1', 'A'.repeat(16) + '8', 'A'.repeat(16) + '\n']) {
    const answer = mergeSecret({ kind: 'login', keys: [], draft: { kind: 'login', password: 'p', totpSecret: value }, saved: null })
    assert.equal(answer.ok, false, value)
    if (!answer.ok) assert.ok(answer.error.message.includes('totpSecret'))
  }
})

test('api_key token keeps the saved one unless given, and only allows visible ASCII with inner spaces', () => {
  const saved: SecretFields = { kind: 'api_key', token: 'old token' }
  const keep = mergeSecret({ kind: 'api_key', keys: [], draft: { kind: 'api_key' }, saved })
  assert.ok(keep.ok)
  if (keep.ok) assert.equal(keep.changed, false)
  const replaced = mergeSecret({ kind: 'api_key', keys: [], draft: { kind: 'api_key', token: 'new token' }, saved })
  assert.ok(replaced.ok)
  if (replaced.ok) assert.equal(replaced.changed, true)
  assert.equal(validToken('a'), true)
  assert.equal(validToken('a b  c'), true)
  for (const token of ['', ' a', 'a ', 'a\tb', 'a\u0000', 'é', 'a\nb']) {
    assert.equal(validToken(token), false, JSON.stringify(token))
    const answer = mergeSecret({ kind: 'api_key', keys: [], draft: { kind: 'api_key', token }, saved: null })
    assert.equal(answer.ok, false)
    if (!answer.ok) assert.ok(answer.error.message.includes('token'))
  }
  const missing = mergeSecret({ kind: 'api_key', keys: [], draft: { kind: 'api_key' }, saved: null })
  assert.equal(missing.ok, false)
})

test('env_bundle merges changed values over saved, then filters to keys', () => {
  const saved: SecretFields = { kind: 'env_bundle', values: { A: '1', B: '2', OLD: '3' } }
  const merged = mergeSecret({
    kind: 'env_bundle',
    keys: ['A', 'B', 'NEW'],
    draft: { kind: 'env_bundle', values: { A: 'changed', NEW: 'line\nbreak' } },
    saved
  })
  assert.ok(merged.ok)
  if (merged.ok) {
    assert.deepEqual(merged.fields, {
      kind: 'env_bundle', values: { A: 'changed', B: '2', NEW: 'line\nbreak' }
    })
    assert.equal(merged.changed, true)
  }
  const filtered = mergeSecret({ kind: 'env_bundle', keys: ['A', 'B'], draft: null, saved })
  assert.ok(filtered.ok)
  if (filtered.ok) {
    assert.deepEqual(filtered.fields, { kind: 'env_bundle', values: { A: '1', B: '2' } })
    assert.equal(filtered.changed, true)
  }
  const same = mergeSecret({ kind: 'env_bundle', keys: ['A', 'B', 'OLD'], draft: null, saved })
  assert.ok(same.ok)
  if (same.ok) assert.equal(same.changed, false)
  const cases: [string[], DraftFields | null][] = [
    [['A'], { kind: 'env_bundle', values: { B: 'x' } }],
    [['A', 'MISSING'], { kind: 'env_bundle', values: { A: 'x' } }],
    [['A'], { kind: 'env_bundle', values: { A: '' } }],
    [['A'], { kind: 'env_bundle', values: { A: 'x\u0000' } }]
  ]
  for (const [keys, draft] of cases) {
    const answer = mergeSecret({ kind: 'env_bundle', keys, draft, saved })
    assert.equal(answer.ok, false, JSON.stringify(keys))
    if (!answer.ok) assert.ok(answer.error.message.includes('values'))
  }
  const missingSaved = mergeSecret({ kind: 'env_bundle', keys: ['A'], draft: { kind: 'env_bundle', values: {} }, saved: null })
  assert.equal(missingSaved.ok, false)
  const proto = mergeSecret({
    kind: 'env_bundle',
    keys: ['__proto__', 'constructor'],
    draft: { kind: 'env_bundle', values: { ['__proto__']: 'x', constructor: 'y' } },
    saved: null
  })
  assert.ok(proto.ok)
  if (proto.ok) {
    const values = proto.fields.kind === 'env_bundle' ? proto.fields.values : {}
    assert.deepEqual(values, { ['__proto__']: 'x', constructor: 'y' })
  }
})

test('stored secret text and byte counts follow the JSON text', () => {
  const fields: SecretFields = { kind: 'login', password: 'é', totpSecret: null }
  const text = storedSecretText(fields)
  assert.equal(text, '{"v":1,"fields":{"kind":"login","password":"é","totpSecret":null}}')
  const bytes = new TextEncoder().encode(text).length
  assert.equal(storedSecretBytes(fields), bytes)
  assert.equal(secretFieldsBytes(fields), new TextEncoder().encode(JSON.stringify(fields)).length)
})
