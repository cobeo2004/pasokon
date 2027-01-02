// Every rule of section 6 for a CredentialDraft, good and bad, with its saved form.

import { assert, test } from 'orca/testing'
import type { CredentialDraft } from '../../vault-protocol.ts'
import { checkDraft, credentialNameOk } from './check-draft.ts'
import { apiDraft, envDraft, loginDraft } from './fixtures.ts'

const ok = (raw: unknown): CredentialDraft => {
  const answer = checkDraft(raw)
  assert.equal(answer.ok, true, JSON.stringify(raw))
  if (!answer.ok) throw new Error('unreachable')
  return answer.draft
}

const bad = (raw: unknown, field: string): void => {
  const answer = checkDraft(raw)
  assert.equal(answer.ok, false, JSON.stringify(raw))
  if (answer.ok) return
  assert.equal(answer.error.code, 'invalid_input')
  assert.ok(answer.error.message.toLowerCase().includes(field.toLowerCase()), answer.error.message)
}

test('the credential name list is shared with the Rust project manifest tests', () => {
  // Same good and bad names as crates/pasokon-core/tests/project/manifest.rs
  // (every_field_rule_has_its_sentence, credentials, and credential_ok).
  const good = ['A-Z_a.z-1', 'Two Words', 'a', '.', '_', '-', 'x'.repeat(64)]
  const badNames = [
    '', ' leading', 'trailing ', ' ', 'a/b', 'a@b', 'a\tb', 'a\nb', 'a\u0000b',
    'é', 'x'.repeat(65)
  ]
  for (const name of good) {
    assert.equal(credentialNameOk(name), true, name)
    assert.equal(ok(loginDraft({ name })).name, name)
  }
  for (const name of badNames) {
    assert.equal(credentialNameOk(name), false, name)
    bad(loginDraft({ name }), 'name')
  }
})

test('notes normalise CRLF, allow line breaks and tabs, and refuse other controls', () => {
  assert.equal(ok(loginDraft({ notes: 'a\r\nb\tc\nd' })).notes, 'a\nb\tc\nd')
  assert.equal(ok(loginDraft({ notes: 'x'.repeat(1000) })).notes.length, 1000)
  for (const notes of ['a\rb', 'a\u0000b', 'a\u0007b', 'a\u007fb', 'a\u0085b', 'x'.repeat(1001)]) {
    bad(loginDraft({ notes }), 'notes')
  }
})

test('policy auto_allow_workspace needs a workspace, and workspaceId is string or null', () => {
  bad(loginDraft({ policy: 'auto_allow_workspace', workspaceId: null }), 'policy')
  assert.equal(ok(loginDraft({ policy: 'auto_allow_workspace', workspaceId: 'ws-local' })).policy, 'auto_allow_workspace')
  bad(loginDraft({ policy: 'other' as never }), 'policy')
  bad(loginDraft({ workspaceId: 5 as never }), 'workspaceId')
})

test('username may be empty, has a limit and refuses control characters', () => {
  assert.equal(ok(loginDraft({ what: { kind: 'login', allowedOrigins: ['https://example.com'], username: '', totp: false } })).what.kind, 'login')
  assert.equal(ok(loginDraft({ what: { kind: 'login', allowedOrigins: ['https://example.com'], username: 'u'.repeat(256), totp: false } })).what.kind, 'login')
  const badNames = ['u'.repeat(257), 'a\nb', 'a\tb', 'a\u0000b', 'a\u007fb']
  for (const username of badNames) {
    bad(loginDraft({ what: { kind: 'login', allowedOrigins: ['https://example.com'], username, totp: false } }), 'username')
  }
})

test('origins are normalised, doubles dropped, and the count and length limits hold', () => {
  const saved = ok(loginDraft({
    what: {
      kind: 'login',
      allowedOrigins: ['https://EXAMPLE.com', 'https://example.com:443/', 'http://localhost:3000/'],
      username: '',
      totp: true
    }
  }))
  assert.deepEqual(saved.what, {
    kind: 'login',
    allowedOrigins: ['https://example.com', 'http://localhost:3000'],
    username: '',
    totp: false
  })
  const twenty = Array.from({ length: 20 }, (_, i) => `https://a${i}.example.com`)
  assert.equal(ok(loginDraft({ what: { kind: 'login', allowedOrigins: twenty, username: '', totp: false } })).what.kind, 'login')
  bad(loginDraft({ what: { kind: 'login', allowedOrigins: [...twenty, 'https://a20.example.com'], username: '', totp: false } }), 'allowedOrigins')
  const long = 'https://' + 'a'.repeat(292)
  assert.equal(ok(loginDraft({ what: { kind: 'login', allowedOrigins: [long], username: '', totp: false } })).what.kind, 'login')
  bad(loginDraft({ what: { kind: 'login', allowedOrigins: ['https://' + 'a'.repeat(293)], username: '', totp: false } }), 'allowedOrigins')
  const marker = 'ORIGIN-MARKER-123'
  const answer = checkDraft(loginDraft({ what: { kind: 'login', allowedOrigins: [`https://${marker}?q`], username: '', totp: false } }))
  assert.equal(answer.ok, false)
  if (!answer.ok) assert.equal(answer.error.message.includes(marker), false)
})

test('hosts are normalised, doubles dropped, and the count and length limits hold', () => {
  const saved = ok(apiDraft({
    what: {
      kind: 'api_key',
      allowedHosts: ['API.Example.com:443', 'api.example.com', 'api.example.com:8443'],
      header: 'Authorization',
      scheme: 'Bearer'
    }
  }))
  assert.deepEqual(saved.what, {
    kind: 'api_key',
    allowedHosts: ['api.example.com', 'api.example.com:8443'],
    header: 'Authorization',
    scheme: 'Bearer'
  })
  const twenty = Array.from({ length: 20 }, (_, i) => `a${i}.example.com`)
  assert.equal(ok(apiDraft({ what: { kind: 'api_key', allowedHosts: twenty, header: 'X-Key', scheme: '' } })).what.kind, 'api_key')
  bad(apiDraft({ what: { kind: 'api_key', allowedHosts: [...twenty, 'a20.example.com'], header: 'X-Key', scheme: '' } }), 'allowedHosts')
  const long = 'a'.repeat(300)
  assert.equal(ok(apiDraft({ what: { kind: 'api_key', allowedHosts: [long], header: 'X-Key', scheme: '' } })).what.kind, 'api_key')
  bad(apiDraft({ what: { kind: 'api_key', allowedHosts: ['a'.repeat(301)], header: 'X-Key', scheme: '' } }), 'allowedHosts')
  bad(apiDraft({ what: { kind: 'api_key', allowedHosts: ['2130706433'], header: 'X-Key', scheme: '' } }), 'allowedHosts')
  bad(apiDraft({ what: { kind: 'api_key', allowedHosts: ['api.localhost'], header: 'X-Key', scheme: '' } }), 'allowedHosts')
})

test('header keeps its letters, has a 64 limit and refuses reserved names', () => {
  assert.equal((ok(apiDraft({ what: { kind: 'api_key', allowedHosts: ['a.example.com'], header: 'X-Api-Key', scheme: '' } })).what as { header: string }).header, 'X-Api-Key')
  assert.equal((ok(apiDraft({ what: { kind: 'api_key', allowedHosts: ['a.example.com'], header: 'x'.repeat(64), scheme: '' } })).what as { header: string }).header.length, 64)
  for (const header of ['', 'x'.repeat(65), 'Bad Header', 'Bad:Header',
    'Host', 'content-length', 'Transfer-Encoding', 'Connection', 'Cookie',
    'Upgrade', 'te', 'Trailer', 'Expect', 'keep-alive', 'Proxy-Thing', 'PROXY-x']) {
    bad(apiDraft({ what: { kind: 'api_key', allowedHosts: ['a.example.com'], header, scheme: '' } }), 'header')
  }
})

test('scheme is visible ASCII without spaces, empty allowed, up to 32 characters', () => {
  assert.equal((ok(apiDraft({ what: { kind: 'api_key', allowedHosts: ['a.example.com'], header: 'X-Key', scheme: '' } })).what as { scheme: string }).scheme, '')
  assert.equal((ok(apiDraft({ what: { kind: 'api_key', allowedHosts: ['a.example.com'], header: 'X-Key', scheme: 'A'.repeat(32) } })).what as { scheme: string }).scheme.length, 32)
  for (const scheme of ['Bearer Token', 'Bearer\t', 'Bearer\n', 'é', 'A'.repeat(33), 'A\u0000']) {
    bad(apiDraft({ what: { kind: 'api_key', allowedHosts: ['a.example.com'], header: 'X-Key', scheme } }), 'scheme')
  }
})

test('setting names follow the contract, are different, and allow __proto__ and constructor', () => {
  const keys = [...Array.from({ length: 48 }, (_, i) => `K${i}`), '__proto__', 'constructor']
  const draft = envDraft({ what: { kind: 'env_bundle', keys } })
  assert.deepEqual(ok(draft).what, { kind: 'env_bundle', keys })
  for (const badKeys of [
    [], ['1A'], ['A-B'], ['A B'], ['A'.repeat(129)],
    ['A', 'A'],
    Array.from({ length: 51 }, (_, i) => `K${i}`)
  ]) {
    bad(envDraft({ what: { kind: 'env_bundle', keys: badKeys } }), 'keys')
  }
})

test('shape errors are invalid_input and never repeat a marker', () => {
  const marker = 'DRAFT-MARKER-9381'
  const badCases: unknown[] = [
    null,
    {},
    { ...loginDraft(), extra: marker },
    loginDraft({ what: { kind: 'login', allowedOrigins: ['https://example.com'], username: marker, totp: 'yes' as never } }),
    apiDraft({ what: { kind: 'api_key', allowedHosts: ['a.example.com'], header: 'X-Key', scheme: '', extra: marker } as never }),
    envDraft({ what: { kind: 'env_bundle', keys: ['A', 5 as never] } })
  ]
  for (const raw of badCases) {
    const answer = checkDraft(raw)
    assert.equal(answer.ok, false)
    if (!answer.ok) {
      assert.equal(answer.error.code, 'invalid_input')
      assert.equal(answer.error.message.includes(marker), false)
    }
  }
  const unknown = checkDraft({ ...loginDraft(), extra: 1 })
  assert.equal(unknown.ok, false)
  if (!unknown.ok) assert.ok(unknown.error.message.toLowerCase().includes('draft'))
})
