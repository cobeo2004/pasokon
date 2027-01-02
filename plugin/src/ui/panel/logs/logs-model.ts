// The logs view: its words, its buttons and the name a saved file gets (plan section 8). Pure.

import { LOADING } from '../../view/words.ts'

export type LogsModel = {
  title: string
  text: string
  /** Over the box, when the lines were cut. */
  note: string | null
  /** In the box's place, while there is nothing in it. */
  empty: string | null
  refused: string | null
  /** How the last save went. */
  status: string | null
  refresh: { disabled: boolean }
  save: { disabled: boolean }
  close: { disabled: boolean }
}

export const SAVE_STATUS = { saved: 'Saved', failed: "Couldn't save the logs." } as const

export function logsModel({
  name,
  lines,
  truncated,
  refused,
  saved,
  lost
}: {
  name: string
  /** Null until they have arrived. */
  lines: readonly string[] | null
  truncated: boolean
  /** Why they could not be fetched. */
  refused: string | null
  saved: keyof typeof SAVE_STATUS | null
  lost: boolean
}): LogsModel {
  /** Nothing but blank lines is no log at all. */
  const blank = lines !== null && lines.every((line) => line.trim() === '')
  return {
    title: `Logs for ${name}`,
    text: blank ? '' : (lines?.join('\n') ?? ''),
    note: truncated && !blank ? 'Only the last lines are shown.' : null,
    empty: lines === null ? (refused ? null : LOADING) : blank ? 'No logs yet.' : null,
    refused,
    status: saved && SAVE_STATUS[saved],
    refresh: { disabled: lost },
    save: { disabled: lost || lines === null || blank },
    close: { disabled: lost }
  }
}

/** Anything a file system might not take, direction marks included, becomes a dash. */
export const fileName = (name: string): string =>
  `${name.normalize('NFC').replace(/[^\p{L}\p{M}\p{Nd} ._-]/gu, '-')}-logs.txt`
