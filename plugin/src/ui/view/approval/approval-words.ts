// Every sentence of the approval card. An agent's words are never put into one: its label and target
// stand in rows of their own.

import type { Approval } from '../../../protocol.ts'
import { errorText } from '../../core/result.ts'

type Kind = Approval['target']['kind']

export const DENY = 'Deny'
export const ALLOW_ONCE = 'Allow once'
export const ALLOW_SESSION = 'Allow for this session'
export const DENYING = 'Denying…'
export const ALLOWING = 'Allowing…'
export const SHOW_ALL = 'Show all'
export const LOOK_FIRST = 'Look at the whole text first.'
export const CREDENTIAL = 'Credential'
export const CALLS_ITSELF = 'Calls itself'
export const TARGETS: Record<Kind, string> = { origin: 'Address', host: 'Host', command: 'Command' }

const ONLY: Record<Kind, string> = { origin: 'this address only', host: 'this host only', command: 'this command only' }
export const sessionLine = (kind: Kind) => `For this session means until pasokon restarts, for ${ONLY[kind]}.`

/** `computer` is its name, or null when it is not known. */
export const titleText = (computer: string | null) =>
  computer === null ? 'An agent asks to use a credential' : `An agent on ${computer} asks to use a credential`
export const saidText = (computer: string | null, credential: string) =>
  computer === null ? `An agent asks to use ${credential}` : `An agent on ${computer} asks to use ${credential}`

export const leftOut = (characters: number) => `… ${characters} characters left out …`
export const countText = (total: number) => `1 of ${total}`
export const showComputer = (name: string) => `Show ${name}`

// Why one ended by itself. None says what became of the credential: an answer on the other page and
// the end can arrive together.
export const ENDED_TAKEN = 'You took control, so that question has ended.'
export const ENDED_TIME = 'That question has ended. Its time was up.'
export const ENDED = errorText('approval_ended')
