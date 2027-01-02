// The full tab's document, which names one Space: {"version":1,"spaceId":"app"} (ui-plan section 6).
// It is only ever read. Pure.

import { errorText } from '../core/result.ts'
import { LOADING, LOST } from '../view/words.ts'

const SPACE_ID = /^[a-z0-9][a-z0-9-]{0,63}$/

/** The Space the file names, or null when it names none. */
export function spaceIn(text: string | null | undefined): string | null {
  if (!text) return null
  try {
    const { version, spaceId } = JSON.parse(text)
    return version === 1 && typeof spaceId === 'string' && SPACE_ID.test(spaceId) ? spaceId : null
  } catch {
    return null
  }
}

/**
 * What the tab says in place of a Space. `file` is undefined until it arrives; `known` says a
 * Snapshot has.
 */
export function nothingText({ file, known, lost }: { file: string | null | undefined; known: boolean; lost: boolean }): string {
  if (file !== undefined && !spaceIn(file)) return "This file doesn't point to a computer."
  if (lost) return LOST
  return file === undefined || !known ? LOADING : errorText('space_not_found')
}
