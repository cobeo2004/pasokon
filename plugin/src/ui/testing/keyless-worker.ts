// The worker of a test rig whose `request` puts the page key in, as a page's does: a test may leave
// `pageKey` out of what it writes. The plugin's rig keeps a key the test gives; the fixture's rig
// replaces it with the store's.

import type { PluginRequestInput, PluginRequestOutput, PluginRequests } from 'orca'
import type { TestWorker } from 'orca/testing'

type Keyless<I> = I extends unknown
  ? 'pageKey' extends keyof I
    ? Omit<I, 'pageKey'> & Partial<Pick<I, 'pageKey'>>
    : I
  : never

export type KeylessWorker = Omit<TestWorker, 'request'> & {
  request<K extends keyof PluginRequests>(
    name: K,
    input?: Keyless<PluginRequestInput<K>>,
    caller?: { panel?: string }
  ): Promise<PluginRequestOutput<K>>
}
