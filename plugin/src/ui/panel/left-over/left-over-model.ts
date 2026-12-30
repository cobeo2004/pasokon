// The left-over computers: labelled ones that no stored computer owns (plan section 8). Pure.

import type { Orphan, Snapshot } from '../../../protocol.ts'
import { backendWord, statusWord } from '../../view/space/status-words.ts'

export type OrphanRow = {
  /** Its runtime id. */
  id: string
  label: string
  facts: string
  /** Present while it runs. */
  stop: { disabled: boolean } | null
  /** True while none of its buttons can be pressed. */
  disabled: boolean
  refused: string | null
}

function started(createdAt: number | null, locale: string): string | null {
  // A time no date can hold would make the formatter throw.
  if (createdAt === null || Number.isNaN(new Date(createdAt).getTime())) return null
  const style: Intl.DateTimeFormatOptions = { dateStyle: 'medium', timeStyle: 'short' }
  let format: Intl.DateTimeFormat
  try {
    format = new Intl.DateTimeFormat(locale, style)
  } catch {
    format = new Intl.DateTimeFormat(undefined, style) // a tag this browser does not know
  }
  return `Started ${format.format(createdAt)}`
}

function facts({ running, backend, workspaceName, createdAt }: Orphan, locale: string): string {
  const from = workspaceName === null ? null : `From ${workspaceName}`
  const word = statusWord({ kind: running ? 'running' : 'stopped' })
  return [word, backendWord(backend), from, started(createdAt, locale)].filter(Boolean).join(' · ')
}

export function leftOverModel({
  snapshot,
  lost,
  pending,
  refused,
  locale
}: {
  snapshot: Snapshot | null
  lost: boolean
  /** Runtime ids whose request has not been answered. */
  pending: ReadonlySet<string>
  refused: ReadonlyMap<string, string>
  locale: string
}): OrphanRow[] {
  return (snapshot?.orphans ?? []).map((orphan) => {
    const disabled = lost || pending.has(orphan.runtimeId)
    return {
      id: orphan.runtimeId,
      label: orphan.label,
      facts: facts(orphan, locale),
      stop: orphan.running ? { disabled } : null,
      disabled,
      refused: refused.get(orphan.runtimeId) ?? null
    }
  })
}
