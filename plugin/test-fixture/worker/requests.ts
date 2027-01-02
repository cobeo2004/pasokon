// Registering the requests the UI makes, with a log of each, and the small ones of them.

import type { PluginRequestInput, PluginRequestOutput, PluginRequests } from 'orca'
import type { OrcaWorkerApi, PanelRequestContext } from 'orca/worker'
import { done, fail } from '../../src/ui/core/result.ts'
import { stale, type State, type Time } from './state.ts'

const KEPT_CALLS = 5000
const NOT_YET = "This isn't here yet."

export type Call = { name: string; input: unknown }

export function createRequests(orca: OrcaWorkerApi, state: State) {
  let calls: Call[] = []

  /** Registers a contract request, noting that the UI made it. */
  function answer<K extends keyof PluginRequests>(
    name: K,
    handler: (input: PluginRequestInput<K>, context: PanelRequestContext) => PluginRequestOutput<K> | Promise<PluginRequestOutput<K>>
  ): void {
    orca.panels.handle(name, (input: PluginRequestInput<K>, context: PanelRequestContext) => {
      calls.push({ name, input: input ?? null })
      if (calls.length > KEPT_CALLS) calls.shift()
      if (state.offline) throw new Error('The fixture is offline.')
      return handler(input, context)
    })
  }

  return {
    answer,
    calls: () => calls,
    clear(): void {
      calls = []
    }
  }
}

export type Requests = ReturnType<typeof createRequests>
export type Answer = Requests['answer']

/** `state.get`, and setup, tab, external viewer, clipboard, teleport and project. */
export function registerRest(answer: Answer, state: State, time: Time): void {
  answer('state.get', () => state.snapshot)
  answer('setup.recheck', () => done(null))
  answer('setup.run', () => done(null))
  answer('setup.copyCommand', () => done(null))

  answer('tab.open', () => done(null))
  answer('external.prepare', () => done({ url: 'http://127.0.0.1:9/x/fixture/', expiresAt: time.now() + 60_000 }))

  const clipboard = ({ spaceId }: { spaceId: string }) =>
    state.find(spaceId)?.lease.owner === 'human' ? done({ bytes: 12 }) : stale()
  answer('clipboard.send', clipboard)
  answer('clipboard.fetch', clipboard)

  answer('teleport.apps', () => done({ apps: [{ id: 'browser', name: 'Web browser' }] }))
  answer('teleport.plan', () =>
    done({
      planId: 'plan-1',
      items: [
        { id: 'bookmarks', label: 'Bookmarks', bytes: 20_480, sensitive: false },
        { id: 'cookies', label: 'Cookies', bytes: 1_048_576, sensitive: true }
      ]
    })
  )
  answer('teleport.run', () => done(null))

  answer('project.run', () => fail('not_supported', NOT_YET))
  answer('project.output', () => fail('not_supported', NOT_YET))
  answer('project.port', () => fail('not_supported', NOT_YET))
}
