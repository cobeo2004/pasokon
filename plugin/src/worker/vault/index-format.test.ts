// The saved index: types, strict parse and one serialised form.

import { assert, test } from 'orca/testing'
import { emptyIndex, parseIndex, serializeIndex, utf8ByteLength, type StoredIndex } from './index-format.ts'
import { apiDraft, envDraft, loginDraft, loginFields, savedRowJson } from './fixtures.ts'

const row = (over: Parameters<typeof savedRowJson>[0] = { what: loginDraft().what }) => savedRowJson(over)

test('an index round-trips with every row field and canonical text', () => {
  const index: StoredIndex = {
    v: 1 as const,
    rows: [
      {
        ...row({
          id: 'a'.repeat(32),
          version: 3,
          name: 'Staging',
          workspace: { id: 'ws-1', name: 'Work' },
          kept: true,
          lastUsed: { at: 123, target: 'https://example.com/login' },
          what: loginDraft().what,
          bytes: 90,
          pending: loginFields('pw', 'A'.repeat(16))
        }),
        state: 'saved' as const
      },
      {
        ...row({ id: 'b'.repeat(32), name: 'Api', what: apiDraft().what, bytes: 50 }),
        state: 'saved' as const
      },
      {
        ...row({ id: 'c'.repeat(32), name: 'Env', what: envDraft().what, bytes: 60 }),
        state: 'saved' as const,
        pending: { kind: 'env_bundle' as const, values: { ['__proto__']: 'x', constructor: 'y' } }
      },
      { state: 'deleting' as const, id: 'd'.repeat(32) }
    ]
  }
  const text = serializeIndex(index)
  assert.deepEqual(parseIndex(text), index)
  assert.equal(serializeIndex(parseIndex(text)!), text)
  assert.deepEqual(emptyIndex(), { v: 1, rows: [] })
  assert.equal(utf8ByteLength('é'), 2)
})

test('anything that is not a complete v1 index parses to null', () => {
  const good = row({ what: loginDraft().what })
  const { version: _version, ...withoutVersion } = good
  const cases: unknown[] = [
    '', '{', '[]', 'null',
    JSON.stringify({ v: 2, rows: [] }),
    JSON.stringify({ v: 1 }),
    JSON.stringify({ v: 1, rows: {}, extra: 1 }),
    JSON.stringify({ v: 1, rows: [] , extra: 1 }),
    JSON.stringify({ v: 1, rows: [{ state: 'deleting', id: 'a'.repeat(32), extra: 1 }] }),
    JSON.stringify({ v: 1, rows: [{ state: 'deleting', id: 'c1' }] }),
    JSON.stringify({ v: 1, rows: [{ state: 'other', id: 'a'.repeat(32) }] }),
    JSON.stringify({ v: 1, rows: [null] }),
    JSON.stringify({ v: 1, rows: [good, { ...good, id: 'bad' }] }),
    JSON.stringify({ v: 1, rows: [good, { ...good, name: 'Other' }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, extra: 1 }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, state: undefined }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, id: 5 }] }),
    JSON.stringify({ v: 1, rows: [withoutVersion] }),
    JSON.stringify({ v: 1, rows: [{ ...good, version: 0 }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, version: -1 }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, version: 1.5 }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, version: '1' }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, bytes: -1 }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, bytes: 1.5 }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, bytes: '5' }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, name: 5 }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, notes: null }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, policy: 'always' }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, workspace: { id: '', name: 'x' } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, workspace: { id: 'w', name: 'x', extra: 1 } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, workspace: 5 }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, what: { kind: 'login' } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, what: { kind: 'login', allowedOrigins: [], username: '', totp: false } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, what: { kind: 'login', allowedOrigins: [5], username: '', totp: false } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, what: { kind: 'login', allowedOrigins: ['x'], username: 5, totp: false } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, what: { kind: 'api_key', allowedHosts: ['a'], header: 'X', scheme: '', extra: 1 } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, what: { kind: 'env_bundle', keys: [] } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, what: { kind: 'env_bundle', keys: [5] } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, what: { kind: 'bogus' } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, lastUsed: { at: 'now', target: 'x' } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, lastUsed: { at: 1, target: 5 } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, lastUsed: { at: 1 } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, kept: 'no' }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, pending: { kind: 'api_key', token: 'a' } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, pending: { kind: 'login', password: 5, totpSecret: null } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, pending: { kind: 'login', password: 'p', totpSecret: null, extra: 1 } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, what: envDraft().what, pending: { kind: 'env_bundle', values: { A: 5 } } }] }),
    JSON.stringify({ v: 1, rows: [{ ...good, what: envDraft().what, pending: { kind: 'env_bundle', values: [] } }] })
  ]
  for (const text of cases) assert.equal(parseIndex(text as string), null, String(text))
})
