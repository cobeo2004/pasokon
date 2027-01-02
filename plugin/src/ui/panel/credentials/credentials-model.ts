// What the Credentials view shows, from the list and the Snapshot. Pure, and no secret reaches it.

import type { Credential, Snapshot, Vault } from '../../../protocol.ts'
import { LOADING, timeText } from '../../view/words.ts'
import { ALL_WORKSPACES, KINDS } from './words.ts'

export type CredentialsInput = {
  state: Vault['state']
  /** Null until a list has arrived. */
  list: readonly Credential[] | null
  /** Why the latest list was not given. */
  refused: string | null
  focused: Snapshot['focused']
  lost: boolean
  /** Credentials whose delete has not been answered. */
  pending: ReadonlySet<string>
  /** Why a delete was not done, by credential. */
  failed: ReadonlyMap<string, string>
  locale: string
  now: number
}

type Button = { label: string; disabled: boolean }
export type CredentialRow = {
  id: string
  name: string
  /** The lines under the name. */
  facts: string[]
  edit: Button
  remove: Button
  refused: string | null
}
export type CredentialsModel = {
  /** In the list's place, or under its message: why there is nothing to list. */
  note: string | null
  refused: string | null
  /** Try again, with a list that was not given. */
  retry: { disabled: boolean } | null
  groups: { title: string; rows: CredentialRow[] }[]
  /** New credential, where it is offered. */
  add: { disabled: boolean } | null
}

const UNAVAILABLE = "Orca can't store secrets safely on this Mac, so credentials are off."

/** What is said in a state of the store in which nothing can be read or saved, and null once it can. */
export const stateNote = (state: Vault['state']): string | null =>
  state === 'unavailable' ? UNAVAILABLE : state === 'starting' ? LOADING : null

function where(what: Credential['what']): string {
  if (what.kind === 'env_bundle') return `${what.keys.length} ${what.keys.length === 1 ? 'setting' : 'settings'}`
  const [first, ...more] = what.kind === 'login' ? what.allowedOrigins : what.allowedHosts
  return more.length ? `${first} and ${more.length} more` : first!
}

function used(lastUsed: Credential['lastUsed'], locale: string, now: number): string {
  if (!lastUsed) return 'Never used'
  const { at, target } = lastUsed
  const time = timeText(at, locale, { hour: 'numeric', minute: '2-digit' })
  if (new Date(at).toDateString() === new Date(now).toDateString()) return `Used at ${time} on ${target}`
  return `Used on ${timeText(at, locale, { day: 'numeric', month: 'short' })}, ${time}, on ${target}`
}

function row(credential: Credential, workspace: string | null, input: CredentialsInput): CredentialRow {
  const { id, name, what, policy, lastUsed } = credential
  const disabled = input.lost || input.pending.has(id)
  return {
    id,
    name,
    facts: [
      [KINDS[what.kind], workspace, where(what)].filter(Boolean).join(' · '),
      policy === 'auto_allow_workspace' ? 'Used without asking' : 'Asks you once per session',
      used(lastUsed, input.locale, input.now)
    ],
    edit: { label: `Edit ${name}`, disabled },
    remove: { label: `Delete ${name}…`, disabled },
    refused: input.failed.get(id) ?? null
  }
}

/** This workspace, all workspaces, other workspaces: each only when it has any, in the list's order. */
function grouped(input: CredentialsInput): CredentialsModel['groups'] {
  const here = input.focused?.local ? input.focused.id : null
  const mine: CredentialRow[] = []
  const all: CredentialRow[] = []
  const others: CredentialRow[] = []
  for (const credential of input.list ?? []) {
    const { workspace } = credential
    if (workspace === null) all.push(row(credential, null, input))
    else if (workspace.id === here) mine.push(row(credential, null, input))
    else others.push(row(credential, workspace.name, input))
  }
  return [
    { title: 'This workspace', rows: mine },
    { title: ALL_WORKSPACES, rows: all },
    { title: 'Other workspaces', rows: others }
  ].filter((group) => group.rows.length > 0)
}

export function credentialsModel(input: CredentialsInput): CredentialsModel {
  const { state, list, refused, lost } = input
  if (state === 'unavailable') return { note: UNAVAILABLE, refused: null, retry: null, groups: [], add: null }
  const add = { disabled: lost }
  if (state === 'starting' || (list === null && refused === null)) {
    return { note: LOADING, refused: null, retry: null, groups: [], add }
  }
  return {
    note: refused === null && list!.length === 0 ? 'No credentials yet.' : null,
    refused,
    retry: refused === null ? null : { disabled: lost },
    groups: grouped(input),
    add
  }
}
