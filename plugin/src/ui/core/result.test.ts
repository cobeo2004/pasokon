import { assert, test } from 'orca/testing'
import type { ErrorCode, Result } from '../../protocol.ts'
import { done, errorText, fail } from './result.ts'

// A Record, so a code added to the contract fails tsc here until it is listed.
const CODES: Record<ErrorCode, true> = {
  not_ready: true,
  space_not_found: true,
  space_not_running: true,
  space_busy: true,
  space_limit_reached: true,
  not_enough_memory: true,
  stale_lease: true,
  viewer_gone: true,
  viewer_elsewhere: true,
  no_local_workspace: true,
  not_supported: true,
  invalid_input: true,
  too_large: true,
  backend_failed: true,
  sync_too_large: true,
  sync_failed: true,
  setup_failed: true,
  server_failed: true,
  manifest_invalid: true,
  human_in_control: true,
  port_blocked: true,
  not_from_page: true,
  approval_ended: true,
  credential_not_found: true,
  credential_name_taken: true,
  credential_approval_denied: true,
  credential_approval_timeout: true,
  origin_mismatch: true,
  draft_gone: true
}

test('done wraps a value', () => {
  const result: Result<{ bytes: number }> = done({ bytes: 3 })
  assert.deepEqual(result, { ok: true, value: { bytes: 3 } })
  const empty: Result = done(null)
  assert.deepEqual(empty, { ok: true, value: null })
})

test('fail carries the code and the message, and fits any Result', () => {
  const result: Result<{ bytes: number }> = fail('too_large', 'That is over 1 MB.')
  assert.deepEqual(result, { ok: false, error: { code: 'too_large', message: 'That is over 1 MB.' } })
})

test('the words for a credential', () => {
  const words: Partial<Record<ErrorCode, string>> = {
    approval_ended: 'That question has ended.',
    credential_not_found: "That credential isn't there any more.",
    credential_name_taken: 'Another credential already has that name.',
    credential_approval_denied: "You didn't allow that credential.",
    credential_approval_timeout: "Nobody answered in time, so the credential wasn't used.",
    origin_mismatch: "That credential isn't allowed on that address.",
    draft_gone: 'Try again in a moment.'
  }
  for (const [code, text] of Object.entries(words)) assert.equal(errorText(code as ErrorCode), text)
})

test('every error code has one plain sentence', () => {
  const seen = new Set<string>()
  for (const code of Object.keys(CODES) as ErrorCode[]) {
    const text = errorText(code)
    assert.ok(text.length > 0, code)
    assert.match(text, /^[A-Za-z].*\.$/)
    assert.ok(!/[.!?]\s/.test(text), `${code} is more than one sentence`)
    assert.ok(!text.includes(code), `${code} shows the code itself`)
    seen.add(text)
  }
  assert.equal(seen.size, Object.keys(CODES).length, 'each code has its own sentence')
})
