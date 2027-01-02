import { assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { backendFailed, envelopeCode, failureForAnswer, mapDaemonFailure, notReady } from './errors.ts'

test('kept daemon codes keep their code and message', () => {
  for (const code of [
    'space_not_found',
    'space_not_running',
    'space_busy',
    'space_limit_reached',
    'not_enough_memory',
    'stale_lease',
    'invalid_input',
    'backend_failed',
    'sync_too_large',
    'sync_failed',
    'manifest_invalid',
    'port_blocked'
  ]) {
    assert.deepEqual(mapDaemonFailure(code, 'A plain sentence.'), {
      code,
      message: 'A plain sentence.'
    })
  }
})

test('the renamed codes map as the contract says', () => {
  assert.deepEqual(mapDaemonFailure('file_too_large', 'Too big.'), {
    code: 'too_large',
    message: 'Too big.'
  })
  assert.deepEqual(mapDaemonFailure('path_not_allowed', 'This computer has no workspace yet.'), {
    code: 'invalid_input',
    message: 'This computer has no workspace yet.'
  })
  assert.deepEqual(mapDaemonFailure('path_not_allowed', undefined), {
    code: 'invalid_input',
    message: errorText('invalid_input')
  })
  assert.deepEqual(mapDaemonFailure('human_in_control', 'Human is in control.'), {
    code: 'space_busy',
    message: 'Human is in control.'
  })
  assert.deepEqual(mapDaemonFailure('daemon_not_running', 'closing'), notReady())
  assert.deepEqual(mapDaemonFailure('version_mismatch', 'different'), notReady())
})

test('anything else is backend_failed with the fixed UI text, never the daemon message', () => {
  const fixed = { code: 'backend_failed', message: errorText('backend_failed') }
  assert.deepEqual(mapDaemonFailure('mystery', 'secret OPERATOR-TOKEN'), fixed)
  assert.deepEqual(mapDaemonFailure(undefined, 'secret'), fixed)
  assert.deepEqual(failureForAnswer(500, 'not an envelope'), fixed)
  assert.deepEqual(failureForAnswer(200, undefined), fixed)
})

test('401 and a 403 without an envelope code are not_ready; a 403 with one uses the table', () => {
  assert.deepEqual(failureForAnswer(401, undefined), {
    code: 'not_ready',
    message: errorText('not_ready')
  })
  assert.deepEqual(
    failureForAnswer(401, { error: { code: 'path_not_allowed', message: 'Not yours.' } }),
    notReady()
  )
  assert.deepEqual(failureForAnswer(403, undefined), notReady())
  assert.deepEqual(failureForAnswer(403, {}), notReady())
  assert.deepEqual(
    failureForAnswer(403, { error: { code: 'path_not_allowed', message: 'This computer has no workspace yet.' } }),
    { code: 'invalid_input', message: 'This computer has no workspace yet.' }
  )
  assert.deepEqual(
    failureForAnswer(403, { error: { code: 'forbidden', message: 'Forbidden.' } }),
    backendFailed()
  )
  assert.deepEqual(
    failureForAnswer(409, { error: { code: 'stale_lease', message: 'Control moved.' } }),
    { code: 'stale_lease', message: 'Control moved.' }
  )
  assert.deepEqual(failureForAnswer(413, undefined), {
    code: 'too_large',
    message: errorText('too_large')
  })
  assert.deepEqual(backendFailed(), {
    code: 'backend_failed',
    message: errorText('backend_failed')
  })
})

test('the envelope code is read only from a string code, else null', () => {
  assert.equal(envelopeCode(undefined), null)
  assert.equal(envelopeCode('not an object'), null)
  assert.equal(envelopeCode({}), null)
  assert.equal(envelopeCode({ error: null }), null)
  assert.equal(envelopeCode({ error: {} }), null)
  assert.equal(envelopeCode({ error: { code: 3 } }), null)
  assert.equal(envelopeCode({ error: { code: 'path_not_allowed', message: 'No.' } }), 'path_not_allowed')
})
