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
/** A list or a delete that got no answer. */
export const UNANSWERED = "pasokon didn't answer. Try again."
