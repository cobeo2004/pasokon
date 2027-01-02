// Fixed words of the Credentials view that its model and its parts share.

import type { CredentialKind } from '../../../protocol.ts'

/**
 * pasokon is loaded into Orca as a development plugin, which other programs on this Mac could change,
 * and so read what is saved. This and the line below go when pasokon is installed as a normal plugin.
 */
export const LOADED_FOR_DEVELOPMENT = true
export const DEVELOPMENT_LINE =
  'Use made-up values for now. pasokon is loaded for development, so other programs here could change it and read these.'

export const KINDS: Record<CredentialKind, string> = { login: 'Login', api_key: 'API key', env_bundle: 'Test settings' }
export const ALL_WORKSPACES = 'All workspaces'

export const grantsText = (count: number) =>
  count === 1 ? '1 approval for this session is in force.' : `${count} approvals for this session are in force.`
export const REVOKE_ALL = 'Revoke all'
export const REVOKING = 'Revoking…'
export const REVOKED = 'Approvals revoked'

const credentials = (count: number) => (count === 1 ? '1 credential' : `${count} credentials`)
export const leftOverText = (workspace: string, count: number) =>
  `The workspace ${workspace} is gone. Its ${credentials(count)} ${count === 1 ? 'is' : 'are'} still saved.`
export const leftOverQuestion = (workspace: string, count: number) =>
  `Delete ${credentials(count)} of ${workspace}? This can't be undone.`
export const KEEP = 'Keep'
export const DELETE_MORE = 'Delete…'
export const DELETE = 'Delete'
/** The button that opens the view, which says how many questions wait in it. */
export const openerText = (questions: number) =>
  questions === 0 ? 'Credentials' : `Credentials, ${questions} ${questions === 1 ? 'question' : 'questions'}`
