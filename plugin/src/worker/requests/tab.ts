// tab.open: writes the .pasokon file safely, shows its workspace, then opens it in the editor.

import type { PluginRequests } from 'orca'
import type { OrcaWorkerApi } from 'orca/worker'
import { done, errorText, fail } from '../../ui/core/result.ts'
import type { Client } from '../daemon/client.ts'
import type { Files } from '../deps.ts'
import { backendFailed, notReady } from '../daemon/errors.ts'
import type { Publisher } from '../state/publisher.ts'
import type { Workspaces } from '../workspaces/list.ts'
import { failed, invalid, isRecord, isString } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']

const SPACE_ID = /^[a-z0-9][a-z0-9-]{0,63}$/
const GITIGNORE = '*'
const dirOf = (workspacePath: string): string => `${workspacePath.replace(/\/+$/, '')}/.pasokon`

export function createTabRequests({
  orca,
  client,
  workspaces,
  publisher,
  files
}: {
  orca: OrcaWorkerApi
  client: Client
  workspaces: Workspaces
  publisher: Publisher
  files: Files
}) {
  async function open(raw: unknown): Promise<Output<'tab.open'>> {
    if (!isRecord(raw) || !isString(raw.spaceId)) return invalid()
    const spaceId = raw.spaceId
    if (!SPACE_ID.test(spaceId)) return invalid()
    if (!client.ready()) return failed(notReady())
    const space = publisher.peek().spaces.find((candidate) => candidate.id === spaceId)
    if (!space) return fail('space_not_found', errorText('space_not_found'))

    let workspace = space.workspace ? workspaces.findLocal(space.workspace.id) : null
    if (!workspace) {
      const focused = workspaces.focused()
      if (focused && focused.local) workspace = workspaces.findLocal(focused.id)
    }
    if (!workspace) return fail('no_local_workspace', errorText('no_local_workspace'))

    const dir = dirOf(workspace.path)
    const gitignorePath = `${dir}/.gitignore`
    const spacePath = `${dir}/${spaceId}.pasokon`
    const wanted = [
      { path: gitignorePath, content: GITIGNORE },
      { path: spacePath, content: JSON.stringify({ version: 1, spaceId }) }
    ]

    const dirKind = files.lstat(dir)
    if (dirKind === 'symlink' || dirKind === 'file' || dirKind === 'other') {
      return failed(backendFailed())
    }
    const pending: { path: string; content: string }[] = []
    if (dirKind === 'dir') {
      for (const target of wanted) {
        const kind = files.lstat(target.path)
        if (kind === 'symlink' || kind === 'dir' || kind === 'other') return failed(backendFailed())
        if (kind === 'file') {
          const current = files.read(target.path)
          if (current === null) return failed(backendFailed())
          if (current !== target.content) pending.push(target)
        } else {
          pending.push(target)
        }
      }
      for (const target of pending) {
        if (!files.write(target.path, target.content)) return failed(backendFailed())
      }
    } else {
      if (!files.mkdir(dir)) return failed(backendFailed())
      if (files.lstat(dir) !== 'dir') return failed(backendFailed())
      for (const target of wanted) {
        if (!files.write(target.path, target.content)) return failed(backendFailed())
      }
    }

    await orca.host.call('workspace.open', { workspaceId: workspace.id })
    await orca.host.call('editor.open', {
      workspaceId: workspace.id,
      path: `.pasokon/${spaceId}.pasokon`
    })
    return done(null)
  }

  return { open }
}
