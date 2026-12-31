// workspace.list triggers: at start, on workspace events and every 5 min, with sync and removal.

import type { OrcaWorkerApi } from 'orca/worker'
import type { Client } from '../daemon/client.ts'
import type { Deps } from '../deps.ts'
import type { Workspaces } from './list.ts'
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

  async function refreshAndSync(): Promise<void> {
    const result = await workspaces.refresh()
    if (result) {
      lastList = result
      if (client.ready()) await syncWorkspaces(client, result)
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
      if (lastList) void syncWorkspaces(client, lastList)
    },
    startTimer: schedule,
    stop() {
      stopped = true
      listTimer?.()
      listTimer = null
    }
  }
}
