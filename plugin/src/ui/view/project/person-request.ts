// `project.run` and `project.port` are only for a person, so they carry a key that a request from
// anywhere else would not have. The page cannot read the real one yet: until `surface.request` adds
// it, this puts a stand-in in its place. The stand-in worker takes any, and pasokon refuses it.

import type { PluginRequestInput, PluginRequestOutput } from 'orca'
import type { Request } from '../../core/state/store.ts'

const PAGE_KEY = 'pending'

/** The input as it goes out. */
export const personInput = <T extends object>(input: T): T & { pageKey: string } => ({ ...input, pageKey: PAGE_KEY })

export const personRequest = <K extends 'project.run' | 'project.port'>(
  request: Request,
  name: K,
  input: Omit<PluginRequestInput<K>, 'pageKey'>
): Promise<PluginRequestOutput<K>> => request(name, personInput(input) as unknown as PluginRequestInput<K>)
