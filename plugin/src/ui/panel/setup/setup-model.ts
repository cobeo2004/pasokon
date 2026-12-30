// The setup list: its heading, one row for each health check, and Check again (plan section 8). Pure.

import type { CheckId, HealthCheck, Snapshot } from '../../../protocol.ts'
import { LOST } from '../../view/words.ts'

export type SetupFix =
  | { kind: 'command'; command: string; label: 'Copy' | 'Copied'; disabled: boolean }
  | { kind: 'action'; label: string; disabled: boolean }

export type SetupRow = {
  id: CheckId
  /** The status in words. */
  word: string
  title: string
  detail: string | null
  muted: boolean
  fix: SetupFix | null
  /** `percent` is null while how far it has got is not known. */
  progress: { percent: number | null } | null
  /** Why the last press on this row was refused. */
  refused: string | null
}

export type SetupModel = {
  heading: string
  rows: SetupRow[]
  recheck: { disabled: boolean; refused: string | null }
}

const WORDS: Record<HealthCheck['status'], string> = {
  ok: 'Ready',
  checking: 'Checking…',
  failed: 'Needs fixing',
  optional_missing: 'Optional'
}

export type SetupInput = {
  snapshot: Snapshot | null
  lost: boolean
  /** Checks whose `setup.run` has not been answered. */
  running: ReadonlySet<CheckId>
  /** Checks whose command was copied just now. */
  copied: ReadonlySet<CheckId>
  refused: ReadonlyMap<CheckId, string>
  rechecking: boolean
  recheckRefused: string | null
}

export function setupModel(input: SetupInput): SetupModel | null {
  const { snapshot, lost } = input
  if (!snapshot || snapshot.health.state === 'ok') return null
  const { state, checks } = snapshot.health
  return listModel(lost ? LOST : state === 'blocked' ? "pasokon isn't ready yet" : 'Checking…', checks, input)
}

/** A row for each of these checks under this heading, and Check again. */
export function listModel(
  heading: string,
  checks: readonly HealthCheck[],
  { snapshot, lost, running, copied, refused, rechecking, recheckRefused }: SetupInput
): SetupModel {
  function fixOf({ id, status, fix, progress }: HealthCheck): SetupFix | null {
    if (!fix || status === 'ok') return null
    // A command is for something wrong. An action stays while its check runs, but cannot be pressed.
    if (fix.kind === 'command') {
      if (status === 'checking') return null
      return { kind: 'command', command: fix.command, label: copied.has(id) ? 'Copied' : 'Copy', disabled: lost }
    }
    const disabled = lost || running.has(id) || progress !== null || status === 'checking'
    return { kind: 'action', label: fix.label, disabled }
  }

  /** The bar follows the check, not the answer to the press. */
  function progressOf({ status, fix, progress }: HealthCheck): SetupRow['progress'] {
    if (progress !== null) return { percent: Math.min(100, Math.max(0, Math.floor(progress * 100 + 1e-9))) }
    return status === 'checking' && fix?.kind === 'action' ? { percent: null } : null
  }

  return {
    heading,
    rows: checks.map((check) => {
      const fix = fixOf(check)
      return {
        id: check.id,
        word: WORDS[check.status],
        title: check.title,
        detail: check.detail || null,
        muted: check.status === 'optional_missing',
        fix,
        progress: progressOf(check),
        // With no button left to press, nothing could ever clear it.
        refused: (fix && refused.get(check.id)) || null
      }
    }),
    recheck: { disabled: lost || rechecking || snapshot?.health.state === 'checking', refused: recheckRefused }
  }
}
