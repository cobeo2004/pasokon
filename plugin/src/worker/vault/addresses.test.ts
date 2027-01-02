// Origins, hosts and header names into their one saved form.

import { assert, test } from 'orca/testing'
import { normalizeHeader, normalizeHost, normalizeOrigin } from './addresses.ts'

test('origins save their canonical origin and refuse everything else', () => {
  const good: [string, string][] = [
    ['https://Example.COM', 'https://example.com'],
    ['https://example.com:443/', 'https://example.com'],
    ['https://example.com:8443', 'https://example.com:8443'],
    ['http://localhost', 'http://localhost'],
    ['http://localhost:3000/', 'http://localhost:3000'],
    ['http://127.0.0.1', 'http://127.0.0.1'],
    ['http://127.0.0.1:5173', 'http://127.0.0.1:5173'],
    ['https://bücher.example', 'https://xn--bcher-kva.example']
  ]
  for (const [input, saved] of good) {
    assert.equal(normalizeOrigin(input), saved, input)
  }
  const bad = [
    '',
    ' https://example.com',
    'https://example.com ',
    'https://exa mple.com',
    'https://example.com\n',
    'https://example.com\u0000',
    'https://example.com?q=1',
    'https://example.com#x',
    'https://user@example.com',
    'https://example.com\\path',
    'https://*.example.com',
    'ftp://example.com',
    'http://example.com',
    'http://192.168.1.1',
    'https://example.com/path',
    'https://example.com//',
    'https://example.com.',
    'https://'
  ]
  for (const input of bad) assert.equal(normalizeOrigin(input), null, JSON.stringify(input))
})

test('hosts save host or host:port, refusing numeric addresses, localhost, wildcards and writes', () => {
  const good: [string, string][] = [
    ['API.Example.com', 'api.example.com'],
    ['api.example.com:443', 'api.example.com'],
    ['api.example.com:8443', 'api.example.com:8443'],
    ['bücher.example', 'xn--bcher-kva.example']
  ]
  for (const [input, saved] of good) assert.equal(normalizeHost(input), saved, input)
  const bad = [
    '',
    ' api.example.com',
    'api.example.com ',
    'api.example.com\n',
    'api.example.com\u0000',
    'api.example.com/path',
    'api.example.com?q=1',
    'api.example.com#x',
    'user@api.example.com',
    'api.example.com\\x',
    '*.example.com',
    'api[1].example.com',
    '127.0.0.1',
    '127.0.0.1:8443',
    '0x7f.1',
    '2130706433',
    'localhost',
    'LOCALHOST:3000',
    'api.localhost',
    'api.example.com.',
    ':443'
  ]
  for (const input of bad) assert.equal(normalizeHost(input), null, JSON.stringify(input))
})

test('header names keep their letters and refuse the reserved and Proxy- names', () => {
  for (const value of ['Authorization', 'X-Api-Key', "X-Weird!#$%&'*+-.^_`|~9"]) {
    assert.equal(normalizeHeader(value), value)
  }
  const bad = [
    '', 'Authorization:', 'X Api', 'X_Api\n',
    'Host', 'host', 'Content-Length', 'content-length', 'Transfer-Encoding',
    'Connection', 'Cookie', 'Upgrade', 'TE', 'te', 'Trailer', 'Expect', 'Keep-Alive',
    'Proxy-Authorization', 'proxy-anything'
  ]
  for (const value of bad) assert.equal(normalizeHeader(value), null, JSON.stringify(value))
})
