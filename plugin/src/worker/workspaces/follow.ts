// workspace.list triggers: at start, on workspace events and every 5 min, with sync and removal.

import type { OrcaWorkerApi } from 'orca/worker'
import type { Client } from '../daemon/client.ts'
import type { Deps } from '../deps.ts'
import type { ListResult, Workspaces } from './list.ts'
import { removeWorkspace, syncWorkspaces } from './sync.ts'

const LIST_PERIOD_MS = 5 * 60_000

export type Follow = {
  refreshAndSync(): Promise<void>
  syncLast(): void
  startTimer(): void
  stop(): void
}

export function followWorkspaces({
  orca,
  deps,
  client,
  workspaces,
  onChange
}: {
  orca: OrcaWorkerApi
  deps: Deps
  client: Client
  workspaces: Workspaces
  onChange: () => void
}): Follow {
  let lastList: Awaited<ReturnType<Workspaces['refresh']>> = null
  let listTimer: (() => void) | null = null
  let stopped = false
  let syncing: Promise<unknown> = Promise.resolve()

  // One sync at a time, and only the newest list: the daemon may finish two in any order.
  function sync(result: ListResult): Promise<unknown> {
    syncing = syncing
      .then(() => (result === lastList && client.ready() ? syncWorkspaces(client, result) : undefined))
      .catch(() => {})
    return syncing
  }

  async function refreshAndSync(): Promise<void> {
    await workspaces.refresh()
    // A request that looked for a workspace may have brought a newer list than this one.
    const result = workspaces.last()
    if (result && result !== lastList) {
      lastList = result
      await sync(result)
    }
    onChange()
  }

  function schedule(): void {
    listTimer?.()
    listTimer = null
    if (stopped) return
    listTimer = deps.clock.setTimer(() => {
      listTimer = null
      if (!stopped) schedule()
      void refreshAndSync()
    }, LIST_PERIOD_MS)
  }

  orca.events.on('workspace.created', () => refreshAndSync())
  orca.events.on('workspace.removed', async (payload) => {
    const id = payload.workspaceListId ?? payload.workspaceId
    if (client.ready()) await removeWorkspace(client, id)
    await refreshAndSync()
  })
  orca.events.on('workspace.changed', async ({ context }) => {
    const id = context?.workspaceId ?? null
    workspaces.setFocused(id)
    if (id && !workspaces.focused()) await refreshAndSync()
    onChange()
  })

  return {
    refreshAndSync,
    syncLast() {
      if (lastList) void sync(lastList)
    },
    startTimer: schedule,
    stop() {
      stopped = true
      listTimer?.()
      listTimer = null
    }
  }
}
