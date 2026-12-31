import { assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { backendFailed, failureForAnswer, mapDaemonFailure, notReady } from './errors.ts'

test('kept daemon codes keep their code and message', () => {
  for (const code of [
    'space_not_found',
    'space_not_running',
    'space_busy',
    'space_limit_reached',
    'not_enough_memory',
    'stale_lease',
    'invalid_input',
    'backend_failed'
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

test('401 and 403 are not_ready; a parsed envelope uses the same table', () => {
  assert.deepEqual(failureForAnswer(401, undefined), {
    code: 'not_ready',
    message: errorText('not_ready')
  })
  assert.deepEqual(failureForAnswer(403, { error: { code: 'forbidden', message: 'Forbidden.' } }), notReady())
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
