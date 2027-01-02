import { assert, test } from 'orca/testing'
import { errorText } from '../../ui/core/result.ts'
import { PAGE_KEY_REQUIRED, type KeyRead, type PageKey, type PageKeyState } from '../page-key.ts'
import {
  createPageKeyGuard,
  GUARDED_REQUESTS,
  isGuarded,
  NOT_FROM_PAGE_MESSAGE,
  type GuardKind,
  type GuardedName
} from './page-guard.ts'

const SOFT: GuardedName = 'lease.take'
const STRICT: GuardedName = 'project.port'

test('the page says a refused key in the words the worker sends', () => {
  assert.equal(errorText('not_from_page'), NOT_FROM_PAGE_MESSAGE)
})

function fakeKey(state: PageKeyState, events?: string[], held: KeyRead = 'held'): PageKey {
  return {
    start: async () => {},
    wait: async () => {
      events?.push('wait')
    },
    check: () => {
      events?.push('check')
      return state
    },
    held: async () => held,
    stop: () => {}
  }
}

const refused = {
  ok: false,
  error: { code: 'not_from_page', message: NOT_FROM_PAGE_MESSAGE }
}

/** A strict request on a Mac that cannot encrypt: the page shows this and repeats nothing. */
const needsSecrets = {
  ok: false,
  error: {
    code: 'not_supported',
    message: "This needs Orca to keep secrets safely on this Mac, and it can't right now."
  }
}

function allowed(kind: GuardKind, state: PageKeyState, required: boolean): boolean {
  if (state === 'ok') return true
  if (kind === 'strict') return false
  if (state === 'unavailable') return true
  if (state === 'missing') return !required
  return false
}

test('the guarded list names every guarded request and whether it is soft or strict', () => {
  assert.deepEqual(GUARDED_REQUESTS, {
    'lease.take': 'soft',
    'lease.handBack': 'soft',
    'viewer.open': 'soft',
    'external.prepare': 'soft',
    'clipboard.send': 'soft',
    'clipboard.fetch': 'soft',
    'space.run': 'soft',
    'orphan.run': 'soft',
    'space.create': 'soft',
    'space.logs': 'soft',
    'project.output': 'soft',
    'project.run': 'strict',
    'project.port': 'strict',
    'credential.list': 'soft',
    'credential.save': 'strict',
    'credential.delete': 'strict',
    'credential.answer': 'strict',
    'credential.leftOver': 'strict'
  })
  assert.equal(NOT_FROM_PAGE_MESSAGE, 'Press it again in Pasokon.')
})

test('soft and strict allow and refuse each key state, including PAGE_KEY_REQUIRED true by parameter', async () => {
  for (const required of [false, true]) {
    for (const kind of ['soft', 'strict'] as const) {
      const name = kind === 'soft' ? SOFT : STRICT
      for (const state of ['ok', 'missing', 'wrong', 'unavailable'] as const) {
        const answer = await createPageKeyGuard(fakeKey(state), required)(
          name,
          { spaceId: 'app' }
        )
        const label = `${kind} ${state} required=${required}`
        if (allowed(kind, state, required)) {
          assert.equal(answer, null, label)
        } else {
          const strictWithoutStore = kind === 'strict' && state === 'unavailable'
          assert.deepEqual(answer, strictWithoutStore ? needsSecrets : refused, label)
        }
      }
    }
  }
})

test('the guard uses PAGE_KEY_REQUIRED by default and waits before checking the key', async () => {
  assert.equal(PAGE_KEY_REQUIRED, true)
  const events: string[] = []
  const guard = createPageKeyGuard(fakeKey('missing', events))
  assert.deepEqual(await guard(SOFT, { spaceId: 'app' }), refused)
  assert.deepEqual(events, ['wait', 'check'])
  assert.equal(await createPageKeyGuard(fakeKey('missing'), false)(SOFT, { spaceId: 'app' }), null)
})

test('the guard reads only the pageKey of a record and treats absent or null as missing', async () => {
  const seen: unknown[] = []
  const key: PageKey = {
    start: async () => {},
    wait: async () => {},
    check: (value) => {
      seen.push(value)
      return value === undefined || value === null ? 'missing' : 'ok'
    },
    held: async () => 'held' as const,
    stop: () => {}
  }
  const guard = createPageKeyGuard(key, false)
  await guard(SOFT, { spaceId: 'app' })
  await guard(SOFT, { spaceId: 'app', pageKey: null })
  await guard(SOFT, null)
  await guard(SOFT, [])
  await guard(SOFT, { spaceId: 'app', pageKey: 'value' })
  assert.deepEqual(seen, [undefined, null, undefined, undefined, 'value'])
})

test('every guarded request is wrapped at registration and no unlisted name is checked', async () => {
  const checks: string[] = []
  const key: PageKey = {
    start: async () => {},
    wait: async () => {},
    check: () => {
      checks.push('checked')
      return 'ok'
    },
    held: async () => 'held' as const,
    stop: () => {}
  }
  const guard = createPageKeyGuard(key)
  for (const name of Object.keys(GUARDED_REQUESTS) as GuardedName[]) {
    const before = checks.length
    assert.equal(await guard(name, {}), null, name)
    assert.equal(checks.length, before + 1, name)
  }
  assert.equal(isGuarded('state.get'), false)
  assert.equal(isGuarded('project.output'), true)
  assert.equal(isGuarded('credential.revoke'), false)
})

test('a store that stopped working never refuses the person, and a strict request says why it cannot run', async () => {
  for (const state of ['missing', 'wrong'] as const) {
    const guard = createPageKeyGuard(fakeKey(state, undefined, 'failed'), true)
    assert.equal(await guard(SOFT, { pageKey: null }), null, state)
    assert.deepEqual(await guard(STRICT, { pageKey: null }), needsSecrets, state)
  }
})

test('a store that is only slow never refuses the person, and a strict request asks for another press', async () => {
  for (const state of ['missing', 'wrong'] as const) {
    const guard = createPageKeyGuard(fakeKey(state, undefined, 'slow'), true)
    assert.equal(await guard(SOFT, { pageKey: null }), null, state)
    assert.deepEqual(await guard(STRICT, { pageKey: null }), refused, state)
  }
})
