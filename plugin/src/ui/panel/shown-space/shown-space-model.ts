// What stands where the shown Space goes: its heading, or why there is none (ui-plan section 8,
// part 3 and the empty states). Pure.

import type { Snapshot, Space } from '../../../protocol.ts'
import { LOST } from '../../view/words.ts'
import { backendWord, statusWord } from '../../view/space/status-words.ts'

export type ShownModel =
  | { kind: 'space'; name: string; meta: string }
  | {
      kind: 'text'
      text: string
      check: { title: string; detail: string } | null
      /** The Space's name, when its lease strip stays above the text so it can be handed back. */
      holding: string | null
    }

const LOADING = 'Loading…'
const CHECKING = 'Checking…'
const NOT_READY = "pasokon isn't ready yet"
const NOT_LOCAL = 'Computers work only with workspaces on this Mac.'
const NO_WORKSPACE = 'Open a workspace, or make a standalone computer.'

function emptyText({ focused }: Snapshot): string {
  if (!focused) return NO_WORKSPACE
  return focused.local ? `${focused.name} has no computer yet.` : NOT_LOCAL
}

export function shownModel({
  snapshot,
  lost,
  space
}: {
  snapshot: Snapshot | null
  lost: boolean
  space: Space | null
}): ShownModel {
  const say = (
    text: string,
    check: { title: string; detail: string } | null = null,
    holding: string | null = null
  ): ShownModel => ({ kind: 'text', text, check, holding })
  if (!snapshot) return say(lost ? LOST : LOADING)
  const { health } = snapshot
  if (health.state !== 'ok') {
    const holding = space && space.lease.owner !== 'agent' ? space.name : null
    // What was wrong is from a Snapshot that may no longer be true.
    if (lost) return say(LOST, null, holding)
    const failed = health.checks.find((check) => check.status === 'failed')
    return say(
      health.state === 'checking' ? CHECKING : NOT_READY,
      failed ? { title: failed.title, detail: failed.detail } : null,
      holding
    )
  }
  // Why there is none comes from a Snapshot that may no longer be true.
  if (!space) return say(lost ? LOST : emptyText(snapshot))
  return { kind: 'space', name: space.name, meta: `${backendWord(space.backend)} · ${statusWord(space.status)}` }
}
