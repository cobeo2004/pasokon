import { assert, test } from 'orca/testing'
import { firstBad, formErrors, type FormValues } from './form-model.ts'

const ADDRESS = 'Enter an address that starts with https://. http:// works only for this Mac.'
const EXTRAS = 'Remove everything but the address, such as names, passwords or anything after ? or #.'

const docker: FormValues = { name: 'Bot', where: 'docker', address: '', hasToken: false }
const remote: FormValues = { name: 'Bot', where: 'remote', address: 'https://box.example', hasToken: true }
const address = (text: string) => formErrors({ ...remote, address: text }).address ?? null

test('a name is needed, up to 60 characters after trimming', () => {
  assert.deepEqual(formErrors(docker), {})
  assert.equal(formErrors({ ...docker, name: '' }).name, 'Give it a name.')
  assert.equal(formErrors({ ...docker, name: '   ' }).name, 'Give it a name.')
  assert.equal(formErrors({ ...docker, name: ` ${'n'.repeat(60)} ` }).name, undefined)
  assert.equal(formErrors({ ...docker, name: 'n'.repeat(61) }).name, 'Use at most 60 characters.')
})

test('Docker asks for no address and no token, whatever is left in them', () => {
  assert.deepEqual(formErrors({ ...docker, address: 'nonsense' }), {})
})

test('https goes anywhere, http only to this Mac', () => {
  const good = [
    'https://box.example',
    '  https://box.example:8443/desk  ',
    'HTTPS://BOX.EXAMPLE',
    'http://localhost:8000',
    'http://127.0.0.1',
    'http://[::1]:9/x',
    'https://10.0.0.4'
  ]
  for (const text of good) assert.equal(address(text), null, text)
  const bad = [
    '',
    'box.example',
    'ftp://box.example',
    'http://box.example',
    'http://10.0.0.4',
    'http://localhost.evil.example',
    'http://127.0.0.1.evil.example',
    'ws://localhost',
    'javascript:alert(1)',
    'file:///etc/hosts',
    'https://'
  ]
  for (const text of bad) assert.equal(address(text), ADDRESS, text)
})

test('nothing but the address: no user, password, query or fragment, empty ones included', () => {
  const extras = [
    'https://me@box.example',
    'https://me:secret@box.example',
    'https://:secret@box.example',
    'https://box.example?t=1',
    'https://box.example/?',
    'https://box.example#a',
    'https://box.example/#',
    'http://me@localhost'
  ]
  for (const text of extras) assert.equal(address(text), EXTRAS, text)
  // Encoded, they are part of the path and not a query.
  assert.equal(address('https://box.example/a%3Fb%23c'), null)
})

test('a remote computer needs its token', () => {
  assert.equal(formErrors({ ...remote, hasToken: false }).token, 'Enter the token.')
  assert.deepEqual(formErrors(remote), {})
})

test('the focus goes to the first field that is wrong, from the top', () => {
  assert.equal(firstBad({}), null)
  assert.equal(firstBad(formErrors({ name: '', where: 'remote', address: '', hasToken: false })), 'name')
  assert.equal(firstBad(formErrors({ ...remote, address: '', hasToken: false })), 'address')
  assert.equal(firstBad(formErrors({ ...remote, hasToken: false })), 'token')
})
