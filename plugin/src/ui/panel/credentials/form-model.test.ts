// The credential form's checks of what is not secret, its scope choices and what it asks to save.
// Every value here is made up.

import { assert, test } from 'orca/testing'
import { credential } from '../../testing/credentials.ts'
import { errors, form, HAS, one, row } from '../../testing/credential-form.ts'
import { credentialDraft, firstBad, NO_SECRET, scopeChoices, type CredentialForm } from './form-model.ts'

test('a good form of each kind has nothing wrong', () => {
  for (const kind of ['login', 'api_key', 'env_bundle'] as const) {
    assert.deepEqual(errors({ kind }), {}, kind)
    assert.equal(firstBad(errors({ kind }), form({ kind })), null)
  }
})

test('the name: empty, too long or with other characters', () => {
  const name = (text: string) => one({ name: text }, 'name')
  assert.equal(name('   '), 'Give it a name.')
  assert.equal(name('n'.repeat(65)), 'Use at most 64 characters.')
  assert.equal(name('n'.repeat(64)), null)
  for (const bad of ['a/b', '<b>', 'naïve', 'tab\there']) {
    assert.equal(name(bad), 'Use letters, numbers, spaces, dots, dashes and underscores.', bad)
  }
  for (const good of ['a', 'A b-c_d.e 9', '  spaced  ']) assert.equal(name(good), null, good)
})

test('the notes are at most 1,000 characters', () => {
  assert.equal(one({ notes: 'n'.repeat(1000) }, 'notes'), null)
  assert.equal(one({ notes: 'n'.repeat(1001) }, 'notes'), 'Use at most 1,000 characters.')
})

test('addresses: https, or http on this Mac alone, with no user name, path or wildcard', () => {
  const addresses = (text: string) => one({ addresses: text }, 'addresses')
  assert.equal(addresses(' \n \n'), 'Enter at least one address.')
  for (const good of [
    'https://example.com',
    'https://example.com/',
    'HTTPS://Example.COM:8443',
    'http://localhost:3000',
    'http://127.0.0.1',
    'https://exämple.com'
  ]) {
    assert.equal(addresses(good), null, good)
  }
  for (const bad of [
    'example.com',
    'http://example.com',
    'ftp://example.com',
    'https:example.com',
    'https://example.com/app',
    'https://user@example.com',
    'https://user:made-up-secret@example.com',
    'https://*.example.com',
    'https://example.com?a=1',
    'https://example.com#x',
    'https://exa mple.com',
    'https://exam\tple.com',
    'https://@example.com',
    'https://example.com\\',
    'https://example.com.',
    'https://'
  ]) {
    assert.equal(
      addresses(bad),
      "That isn't an address like https://example.com. http:// works only for localhost.",
      bad
    )
  }
  const many = (n: number) => Array.from({ length: n }, (_, i) => `https://h${i}.example.com`).join('\n')
  assert.equal(addresses(many(20)), null)
  assert.equal(addresses(`${many(20)}\n\n`), null)
  assert.equal(addresses(many(21)), 'Use at most 20.')
})

test('hosts: a name, with a port or not, never an address in numbers or localhost', () => {
  const hosts = (text: string) => one({ kind: 'api_key', hosts: text }, 'hosts')
  assert.equal(hosts(''), 'Enter at least one host.')
  for (const good of ['api.example.com', 'api.example.com:8443', 'a_b.example', 'intranet', 'localhost.example']) {
    assert.equal(hosts(good), null, good)
  }
  for (const bad of [
    'https://api.example.com',
    'api.example.com/v1',
    'user@api.example.com',
    '*.example.com',
    'api.example.com:port',
    'api.example.com:99999',
    'api.example.com:',
    'localhost',
    'LocalHost:3000',
    'localhost.',
    'foo.localhost',
    'api.example.com.',
    'a[1]',
    'exam\tple.com',
    '2130706433',
    '127.0.0.1',
    '127.1',
    '0x7f.0.0.1',
    '10.0.0.1:443',
    '[::1]',
    'two words',
    'a?b',
    'a#b'
  ]) {
    assert.equal(hosts(bad), "That isn't a host like api.example.com.", bad)
  }
  assert.equal(hosts(Array.from({ length: 21 }, (_, i) => `h${i}.example.com`).join('\n')), 'Use at most 20.')
})

test('a wrong line is named by its number, counting every line, and never quoted', () => {
  assert.equal(
    one({ addresses: 'https://a.example\n\nnot one' }, 'addresses'),
    "Line 3 isn't an address like https://example.com. http:// works only for localhost."
  )
  assert.equal(
    one({ addresses: 'nor this\n' }, 'addresses'),
    "Line 1 isn't an address like https://example.com. http:// works only for localhost."
  )
  assert.equal(one({ kind: 'api_key', hosts: 'a.example\nb.example/x' }, 'hosts'), "Line 2 isn't a host like api.example.com.")
})

test('the header: a header name, and not one pasokon sets itself', () => {
  const header = (text: string) => one({ kind: 'api_key', header: text }, 'header')
  for (const bad of ['', '  ', 'X Api Key', 'X-Key:', 'n'.repeat(65)]) {
    assert.equal(header(bad), 'Enter a header name, such as Authorization.', bad)
  }
  for (const refused of ['Host', 'content-length', 'TRANSFER-ENCODING', 'Connection', 'Cookie', 'Upgrade', 'te', 'Trailer', 'EXPECT', 'Keep-Alive', 'Proxy-Authorization', 'proxy-x']) {
    assert.equal(header(refused), "That header can't be used.", refused)
  }
  for (const good of ['Authorization', 'X-API-Key', 'X-Proxy-Key', 'Proxy', 'n'.repeat(64)]) assert.equal(header(good), null, good)
})

test('what stands before the key is at most 32 visible characters, and may be empty', () => {
  const scheme = (text: string) => one({ kind: 'api_key', scheme: text }, 'scheme')
  for (const good of ['', 'Bearer', 'Token', 'n'.repeat(32), ' Bearer ']) assert.equal(scheme(good), null, good)
  for (const bad of ['n'.repeat(33), 'two words', 'é', 'a\tb']) assert.equal(scheme(bad), 'Use at most 32 plain characters.', bad)
})

test('the user name is at most 256 characters', () => {
  assert.equal(one({ username: 'u'.repeat(256) }, 'username'), null)
  assert.equal(one({ username: 'u'.repeat(257) }, 'username'), 'Use at most 256 characters.')
  assert.equal(one({ kind: 'api_key', username: 'u'.repeat(257) }, 'username'), null)
})

test('one address or host of more than 300 characters is a wrong line', () => {
  const long = (start: string, length: number) => start + 'a'.repeat(length - start.length)
  assert.equal(one({ addresses: long('https://', 300) }, 'addresses'), null)
  assert.equal(
    one({ addresses: `https://a.example\n${long('https://', 301)}` }, 'addresses'),
    "Line 2 isn't an address like https://example.com. http:// works only for localhost."
  )
  assert.equal(one({ kind: 'api_key', hosts: long('', 300) }, 'hosts'), null)
  assert.equal(one({ kind: 'api_key', hosts: long('', 301) }, 'hosts'), "That isn't a host like api.example.com.")
})

test('the scope: this workspace, a saved other one, then all workspaces', () => {
  const here = { id: 'ws-docs', name: 'docs', local: true }
  const choices = (...given: Parameters<typeof scopeChoices>) => scopeChoices(...given).map((c) => [c.id, c.label])
  assert.deepEqual(choices(here, null), [['ws-docs', 'This workspace (docs)'], [null, 'All workspaces']])
  assert.deepEqual(choices(here, credential()), [['ws-docs', 'This workspace (docs)'], [null, 'All workspaces']])
  assert.deepEqual(choices(here, credential({ workspace: { id: 'ws-app', name: 'app' } })), [
    ['ws-docs', 'This workspace (docs)'],
    ['ws-app', 'app'],
    [null, 'All workspaces']
  ])
  assert.deepEqual(choices({ ...here, local: false }, null), [[null, 'All workspaces']])
  assert.deepEqual(choices(null, credential()), [['ws-docs', 'docs'], [null, 'All workspaces']])
})

test('what is asked to be saved holds no secret, trimmed, and only its own kind’s fields', () => {
  assert.deepEqual(credentialDraft(form({ name: ' Staging ', addresses: ' https://a.example \n\n https://b.example' })), {
    name: 'Staging',
    notes: '',
    policy: 'ask_per_session',
    workspaceId: 'ws-docs',
    what: { kind: 'login', allowedOrigins: ['https://a.example', 'https://b.example'], username: 'made-up-user', totp: false }
  })
  assert.deepEqual(credentialDraft(form({ kind: 'api_key', header: ' X-Key ', scheme: ' ' })).what, {
    kind: 'api_key',
    allowedHosts: ['api.example.com'],
    header: 'X-Key',
    scheme: ''
  })
  const rows = [row(' A '), row('', NO_SECRET), row('B', NO_SECRET, true)]
  assert.deepEqual(credentialDraft(form({ kind: 'env_bundle', settings: rows })).what, { kind: 'env_bundle', keys: ['A', 'B'] })
  assert.equal(credentialDraft(form({ workspaceId: null, policy: 'auto_allow_workspace' })).policy, 'ask_per_session')
  assert.equal(credentialDraft(form({ policy: 'auto_allow_workspace' })).policy, 'auto_allow_workspace')
})

test('whether it has an authenticator secret says what will be stored', () => {
  const totp = (over: Partial<CredentialForm>) => (credentialDraft(form(over)).what as { totp: boolean }).totp
  assert.equal(totp({}), false)
  assert.equal(totp({ totp: { ...HAS, form: 'right' } }), true)
  assert.equal(totp({ editing: true, totp: { ...NO_SECRET, form: 'right', saved: true } }), true)
  assert.equal(totp({ editing: true, totp: { ...NO_SECRET, form: 'right' } }), false)
})
