// The question a computer whose workspace was removed asks in its row (plan section 8). Pure.

import type { Space } from '../../../protocol.ts'
import { removeLabel } from '../../view/words.ts'

export type RemovedQuestion = {
  text: string
  remove: 'Delete…' | 'Remove…'
  disabled: boolean
  refused: string | null
  /** What the buttons stand for. */
  key: string
}

export function removedModel({
  space,
  lost,
  pending,
  refused
}: {
  space: Space
  lost: boolean
  /** Computers whose answer has not come back. */
  pending: ReadonlySet<string>
  refused: ReadonlyMap<string, string>
}): RemovedQuestion | null {
  const { removedWorkspace } = space
  if (removedWorkspace === null) return null
  return {
    text: `${removedWorkspace} was removed. Keep its computer?`,
    remove: removeLabel(space.backend),
    disabled: lost || pending.has(space.id) || space.status.kind === 'busy',
    refused: refused.get(space.id) ?? null,
    key: removedWorkspace
  }
}
