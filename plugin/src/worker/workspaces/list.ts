// workspace.list, which workspaces are local, and the focused one.

import type { OrcaWorkerApi } from 'orca/worker'
import type { Snapshot } from '../../protocol.ts'

export type WorkspaceRow = {
  id: string
  name: string
  path: string
  hostId: string | null
  projectId: string | null
  local: boolean
}

export type ListResult = {
  workspaces: WorkspaceRow[]
  wholeCount: number
  truncated: boolean
}

export type Focused = Snapshot['focused']

const WSL_PREFIXES = ['\\\\wsl.localhost\\', '\\\\wsl$\\', '//wsl.localhost/']

export function isWslPath(path: string): boolean {
  const lower = path.toLowerCase()
  return WSL_PREFIXES.some((prefix) => lower.startsWith(prefix))
}

export function isAbsolutePath(path: string): boolean {
  return path.startsWith('/') || /^[A-Za-z]:[\\/]/.test(path)
}

export function isLocalWorkspace(row: { hostId: string | null; path: string }): boolean {
  return (
    (row.hostId === null || row.hostId === 'local') &&
    isAbsolutePath(row.path) &&
    !isWslPath(row.path)
  )
}

export type Workspaces = {
  refresh(): Promise<ListResult | null>
  last(): ListResult | null
  /** The latest list answer, or null when the latest call failed. */
  latest(): ListResult | null
  localRows(): { id: string; name: string; path: string }[]
  findLocal(id: string): WorkspaceRow | null
  findLocalForLaunch(id: string): WorkspaceRow | null
  setFocused(id: string | null): void
  focused(): Focused
}

export function createWorkspaces(
  orca: OrcaWorkerApi,
  { onChange, onList }: { onChange: () => void; onList?: () => void }
): Workspaces {
  let rows: WorkspaceRow[] = []
  let lastResult: ListResult | null = null
  let latestResult: ListResult | null = null
  let focusedId: string | null = null
  let asked = 0
  let applied = 0

  function focused(): Focused {
    if (!focusedId) return null
    const row = rows.find((candidate) => candidate.id === focusedId)
    if (!row) return null
    return { id: row.id, name: row.name, local: row.local }
  }

  return {
    async refresh() {
      const turn = ++asked
      let answer
      try {
        answer = await orca.host.call('workspace.list')
      } catch {
        if (turn >= applied) {
          latestResult = null
          onList?.()
        }
        return null
      }
      // An older answer that comes last must not undo a newer one: it would sync as complete.
      if (turn < applied) return null
      applied = turn
      const list = Array.isArray(answer?.workspaces) ? answer.workspaces : []
      rows = list.map((row) => {
        const hostId = typeof row.hostId === 'string' ? row.hostId : null
        const projectId = typeof row.projectId === 'string' ? row.projectId : null
        const path = typeof row.path === 'string' ? row.path : ''
        return {
          id: String(row.id),
          name: String(row.name),
          path,
          hostId,
          projectId,
          local: isLocalWorkspace({ hostId, path })
        }
      })
      const result: ListResult = {
        workspaces: rows,
        wholeCount: list.length,
        truncated: answer.truncated === true
      }
      lastResult = result
      latestResult = result
      onList?.()
      onChange()
      return result
    },
    last: () => lastResult,
    latest: () => latestResult,
    localRows: () =>
      rows.filter((row) => row.local).map(({ id, name, path }) => ({ id, name, path })),
    findLocal: (id) => {
      const row = rows.find((candidate) => candidate.id === id)
      return row && row.local ? row : null
    },
    findLocalForLaunch: (id) => {
      const direct = rows.find((candidate) => candidate.id === id)
      if (direct) return direct.local ? direct : null
      const split = id.indexOf('::')
      if (split < 0) return null
      const projectId = id.slice(0, split)
      const path = id.slice(split + 2)
      const matches = rows.filter(
        (candidate) => candidate.projectId === projectId && candidate.path === path
      )
      return matches.length === 1 && matches[0]!.local ? matches[0]! : null
    },
    setFocused(id) {
      focusedId = id
      onChange()
    },
    focused
  }
}
