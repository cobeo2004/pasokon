// What still needs fixing while pasokon is ready: the row at the foot of the sidebar, and the Setup
// list of just those checks that it opens. Pure.

import type { CheckId, Snapshot } from '../../../protocol.ts'
import { listModel, type SetupInput, type SetupModel } from './setup-model.ts'

export const fixesText = (count: number): string =>
  count === 1 ? '1 thing needs fixing' : `${count} things need fixing`

/**
 * The failed checks, and any already `listed` that is still being fixed. None while health is not ok,
 * when the whole of Setup is on show.
 */
export function toFix(snapshot: Snapshot | null, listed: ReadonlySet<CheckId>): CheckId[] {
  if (snapshot?.health.state !== 'ok') return []
  return snapshot.health.checks
    .filter(
      ({ id, status, progress }) =>
        status === 'failed' ||
        (listed.has(id) && status !== 'ok' && (status === 'checking' || progress !== null))
    )
    .map((check) => check.id)
}

export function fixesModel(input: SetupInput, listed: ReadonlySet<CheckId>): SetupModel | null {
  const ids = new Set(toFix(input.snapshot, listed))
  if (!ids.size) return null
  // The row that opens the list says what it is, so it has no heading.
  return listModel('', input.snapshot!.health.checks.filter((check) => ids.has(check.id)), input)
}
