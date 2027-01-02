// Adds the page key to the requests only a person may make. The key is kept here, in memory, and
// goes nowhere else: not into the page, a log, storage or an error.

import type { PluginRequestInput, PluginRequests } from 'orca'
import type { Result } from '../../../protocol.ts'
import { errorText, fail } from '../../core/result.ts'
import type { Request } from '../../core/state/store.ts'
import type { Bridge } from './bridge.ts'

type Held<I> = I extends unknown ? ('pageKey' extends keyof I ? I['pageKey'] : never) : never

/** Exactly the requests whose input has `pageKey`. */
export type KeyedRequest = {
  [K in keyof PluginRequests]: 'pageKey' extends keyof PluginRequestInput<K> ? K : never
}[keyof PluginRequests]

/**
 * What each carries when the page has no key: null, so that the worker decides, or where the type
 * does not allow that, an empty string, which it refuses. The type holds the list to `KeyedRequest`:
 * one missing or one too many fails the type check.
 */
const WITHOUT_KEY: { [K in KeyedRequest]: Held<PluginRequestInput<K>> } = {
  'lease.take': null,
  'lease.handBack': null,
  'viewer.open': null,
  'external.prepare': null,
  'clipboard.send': null,
  'clipboard.fetch': null,
  'space.run': null,
  'orphan.run': null,
  'space.create': null,
  'space.logs': null,
  'project.output': null,
  'project.run': '',
  'project.port': '',
  'credential.list': null,
  'credential.save': '',
  'credential.delete': '',
  'credential.answer': '',
  'credential.leftOver': ''
}

const isKeyed = (name: string): name is KeyedRequest => Object.hasOwn(WITHOUT_KEY, name)

function notFromPage(answer: unknown): boolean {
  const result = answer as Result | null
  return result?.ok === false && result.error.code === 'not_from_page'
}

/** The bridge's `request`, with the key on the requests that need it. Reads the key at once. */
export function createPageKeyRequest({ request, readPageKey }: Pick<Bridge, 'request' | 'readPageKey'>): Request {
  let key: string | null = null
  /** The read on its way. Only requests with a key wait for it. */
  let reading: Promise<void> | null = null

  function read(): Promise<void> {
    reading ??= readPageKey().then((value) => {
      key = value
      reading = null
    })
    return reading
  }

  void read()

  const send = request as unknown as (name: string, input: unknown) => Promise<unknown>

  async function keyed(name: KeyedRequest, input: unknown, still = () => true): Promise<unknown> {
    const once = () => send(name, { ...(input as object), pageKey: key ?? WITHOUT_KEY[name] })
    if (reading) {
      await reading
      if (!still()) return fail('viewer_gone', errorText('viewer_gone'))
    }
    const answer = await once()
    if (!notFromPage(answer)) return answer
    // The worker has a new key since the read. Once more, and that answer stands.
    await read()
    return still() ? once() : answer
  }

  // Every other request is passed straight on, so that input keeps its order and waits for nothing.
  return ((name: string, input?: unknown, options?: { still: () => boolean }) =>
    isKeyed(name) ? keyed(name, input, options?.still) : send(name, input)) as Request
}
