// Telling the daemon which workspaces exist and which one was removed.

import { TIMEOUTS, type Client } from '../daemon/client.ts'
import type { ListResult } from './list.ts'

export type SyncBody = {
  workspaces: { id: string; name: string; path: string }[]
  complete: boolean
}

export function syncBody(result: ListResult): SyncBody {
  return {
    workspaces: result.workspaces
      .filter((row) => row.local)
      .map(({ id, name, path }) => ({ id, name, path })),
    complete: !result.truncated && result.wholeCount > 0
  }
}

export async function syncWorkspaces(client: Client, result: ListResult): Promise<boolean> {
  const answer = await client.post('/workspaces/sync', syncBody(result), TIMEOUTS.change)
  return answer.ok
}

export async function removeWorkspace(client: Client, id: string): Promise<boolean> {
  const answer = await client.post('/workspaces/removed', { id }, TIMEOUTS.change)
  return answer.ok
}
