// workspace.list, which workspaces are local, and the focused one.

import type { OrcaWorkerApi } from 'orca/worker'
import type { Snapshot } from '../../protocol.ts'

export type WorkspaceRow = {
  id: string
  name: string
  path: string
  hostId: string | null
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
  localRows(): { id: string; name: string; path: string }[]
  findLocal(id: string): WorkspaceRow | null
  setFocused(id: string | null): void
  focused(): Focused
}

export function createWorkspaces(
  orca: OrcaWorkerApi,
  { onChange }: { onChange: () => void }
): Workspaces {
  let rows: WorkspaceRow[] = []
  let lastResult: ListResult | null = null
  let focusedId: string | null = null

  function focused(): Focused {
    if (!focusedId) return null
    const row = rows.find((candidate) => candidate.id === focusedId)
    if (!row) return null
    return { id: row.id, name: row.name, local: row.local }
  }

  return {
    async refresh() {
      let answer
      try {
        answer = await orca.host.call('workspace.list')
      } catch {
        return null
      }
      const list = Array.isArray(answer?.workspaces) ? answer.workspaces : []
      rows = list.map((row) => {
        const hostId = typeof row.hostId === 'string' ? row.hostId : null
        const path = typeof row.path === 'string' ? row.path : ''
        return {
          id: String(row.id),
          name: String(row.name),
          path,
          hostId,
          local: isLocalWorkspace({ hostId, path })
        }
      })
      const result: ListResult = {
        workspaces: rows,
        wholeCount: list.length,
        truncated: answer.truncated === true
      }
      lastResult = result
      onChange()
      return result
    },
    last: () => lastResult,
    localRows: () =>
      rows.filter((row) => row.local).map(({ id, name, path }) => ({ id, name, path })),
    findLocal: (id) => {
      const row = rows.find((candidate) => candidate.id === id)
      return row && row.local ? row : null
    },
    setFocused(id) {
      focusedId = id
      onChange()
    },
    focused
  }
}
