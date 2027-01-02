// The list and the leftOver view a Snapshot and credential.list show, field by field.

import type { Credential, Vault } from '../../vault-protocol.ts'
import type { ListResult } from '../workspaces/list.ts'
import type { IndexRow, SavedRow } from './index-format.ts'

export type LeftOver = Vault['leftOver'][number]
export type VaultState = Vault['state']

const cloneWhat = (what: SavedRow['what']): Credential['what'] => {
  if (what.kind === 'login') {
    return {
      kind: 'login',
      allowedOrigins: [...what.allowedOrigins],
      username: what.username,
      totp: what.totp
    }
  }
  if (what.kind === 'api_key') {
    return {
      kind: 'api_key',
      allowedHosts: [...what.allowedHosts],
      header: what.header,
      scheme: what.scheme
    }
  }
  return { kind: 'env_bundle', keys: [...what.keys] }
}

const compareNames = (left: string, right: string): number => {
  const a = left.toLowerCase()
  const b = right.toLowerCase()
  return a < b ? -1 : a > b ? 1 : 0
}

/** The saved rows as Credential, never the row itself, by name without case then id. */
export function credentialsList(rows: IndexRow[]): Credential[] {
  const list: Credential[] = []
  for (const row of rows) {
    if (row.state !== 'saved') continue
    list.push({
      id: row.id,
      name: row.name,
      notes: row.notes,
      workspace: row.workspace ? { id: row.workspace.id, name: row.workspace.name } : null,
      policy: row.policy,
      lastUsed: row.lastUsed ? { at: row.lastUsed.at, target: row.lastUsed.target } : null,
      what: cloneWhat(row.what)
    })
  }
  list.sort((left, right) => compareNames(left.name, right.name) || (left.id < right.id ? -1 : left.id > right.id ? 1 : 0))
  return list
}

/** Saved credentials of workspaces Orca no longer lists, with kept false, ordered by name. */
export function leftOverOf(rows: IndexRow[], latest: ListResult | null): LeftOver[] {
  if (latest === null || latest.truncated || latest.workspaces.length === 0) return []
  const listed = new Set(latest.workspaces.map((row) => row.id))
  const groups = new Map<string, LeftOver>()
  for (const row of rows) {
    if (row.state !== 'saved' || row.workspace === null || row.kept) continue
    if (listed.has(row.workspace.id)) continue
    const group = groups.get(row.workspace.id)
    if (group) group.count += 1
    else groups.set(row.workspace.id, {
      workspaceId: row.workspace.id,
      workspaceName: row.workspace.name,
      count: 1
    })
  }
  return [...groups.values()].sort(
    (left, right) =>
      compareNames(left.workspaceName, right.workspaceName) ||
      (left.workspaceId < right.workspaceId ? -1 : left.workspaceId > right.workspaceId ? 1 : 0)
  )
}

export function vaultView(state: VaultState, rev: number, leftOver: LeftOver[]): Vault {
  return { state, rev, approvals: [], grants: 0, leftOver }
}
