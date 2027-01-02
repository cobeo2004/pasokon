// The logs view, which also shows a project's output: its words, its buttons and the name a saved
// file gets. Pure.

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

export type LogsSource = 'logs' | 'output'

const WORDS = {
  logs: { title: 'Logs for', empty: 'No logs yet.', failed: "Couldn't save the logs." },
  output: { title: 'Output on', empty: 'No output yet.', failed: "Couldn't save the output." }
} as const

/** How a save went, in words. */
export const saveText = (how: 'saved' | 'failed', source: LogsSource): string =>
  how === 'saved' ? 'Saved' : WORDS[source].failed

export function logsModel({
  source = 'logs',
  name,
  lines,
  truncated,
  refused,
  saved,
  lost
}: {
  source?: LogsSource
  name: string
  /** Null until they have arrived. */
  lines: readonly string[] | null
  truncated: boolean
  /** Why they could not be fetched. */
  refused: string | null
  saved: 'saved' | 'failed' | null
  lost: boolean
}): LogsModel {
  /** Nothing but blank lines is no log at all. */
  const blank = lines !== null && lines.every((line) => line.trim() === '')
  const words = WORDS[source]
  return {
    title: `${words.title} ${name}`,
    text: blank ? '' : (lines?.join('\n') ?? ''),
    note: truncated && !blank ? 'Only the last lines are shown.' : null,
    empty: lines === null ? (refused ? null : LOADING) : blank ? words.empty : null,
    refused,
    status: saved && saveText(saved, source),
    refresh: { disabled: lost },
    save: { disabled: lost || lines === null || blank },
    close: { disabled: lost }
  }
}

/** Anything a file system might not take, direction marks included, becomes a dash. */
export const fileName = (name: string, source: LogsSource = 'logs'): string =>
  `${name.normalize('NFC').replace(/[^\p{L}\p{M}\p{Nd} ._-]/gu, '-')}-${source}.txt`
