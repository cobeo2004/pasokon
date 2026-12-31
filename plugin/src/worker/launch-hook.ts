// The agent.launch.before hook: adds the Space id and agent label for local workspaces with a Space.

import type { OrcaWorkerApi } from 'orca/worker'
import type { Space } from '../protocol.ts'
import type { Workspaces } from './workspaces/list.ts'

const MAX_LABEL = 80
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/g

function cleanLabel(agent: string): string {
  return [...agent.replace(CONTROL, '')].slice(0, MAX_LABEL).join('')
}

export function registerLaunchHook(
  orca: OrcaWorkerApi,
  { workspaces, spaces }: { workspaces: Workspaces; spaces: () => readonly Space[] }
): void {
  orca.hooks.on('agent.launch.before', (event, next) => {
    try {
      if (typeof event.workspaceId !== 'string' || event.workspaceId.length === 0) return
      const workspace = workspaces.findLocalForLaunch(event.workspaceId)
      if (!workspace) return
      const space = spaces().find((candidate) => candidate.workspace?.id === workspace.id)
      if (!space) return
      const label = typeof event.agent === 'string' ? cleanLabel(event.agent) : ''
      if (!label) return
      return next({
        ...event,
        env: {
          ...event.env,
          PASOKON_SPACE_ID: space.id,
          PASOKON_AGENT_LABEL: label
        }
      })
    } catch {
      return
    }
  })
}
