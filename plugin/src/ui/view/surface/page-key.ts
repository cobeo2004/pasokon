// Adds the page key to the requests only a person may make. The key is kept here, in memory, and
// goes nowhere else: not into the page, a log, storage or an error.

import type { PluginRequestInput, PluginRequests } from 'orca'
import type { Result } from '../../../protocol.ts'
import type { Request } from '../../core/state/store.ts'
import type { Bridge } from './bridge.ts'

type Held<I> = I extends unknown ? ('pageKey' extends keyof I ? I['pageKey'] : never) : never

/** Exactly the requests whose input has `pageKey`. */
export type KeyedRequest = {
  [K in keyof PluginRequests]: 'pageKey' extends keyof PluginRequestInput<K> ? K : never
}[keyof PluginRequests]

/**
 * What each carries when the page has no key, as far as its type allows: nothing, so that the worker
 * decides, or an empty string, which it refuses. The type holds the list to `KeyedRequest`: one
 * missing or one too many fails the type check.
 */
const WITHOUT_KEY: { [K in KeyedRequest]: Held<PluginRequestInput<K>> } = {
  'lease.take': undefined,
  'lease.handBack': undefined,
  'viewer.open': undefined,
  'external.prepare': undefined,
  'clipboard.send': undefined,
  'clipboard.fetch': undefined,
  'project.run': '',
  'project.port': ''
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

  async function keyed(name: KeyedRequest, input: unknown): Promise<unknown> {
    const once = () => {
      const pageKey = key ?? WITHOUT_KEY[name]
      return send(name, pageKey === undefined ? input : { ...(input as object), pageKey })
    }
    if (reading) await reading
    const answer = await once()
    if (!notFromPage(answer)) return answer
    // The worker has a new key since the read. Once more, and that answer stands.
    await read()
    return once()
  }

  // Every other request is passed straight on, so that input keeps its order and waits for nothing.
  return ((name: string, input?: unknown) => (isKeyed(name) ? keyed(name, input) : send(name, input))) as Request
}
