// The full tab of a `.pasokon` file, which names one Space: {"version":1,"spaceId":"app"}.

import type { EditorContent } from 'orca/frame'
import { startPage } from './page.ts'

const SPACE_ID = /^[a-z0-9][a-z0-9-]{0,63}$/

function spaceIn(content: EditorContent): string | null {
  if (content.kind !== 'text') return null
  try {
    const { version, spaceId } = JSON.parse(content.text)
    return version === 1 && typeof spaceId === 'string' && SPACE_ID.test(spaceId) ? spaceId : null
  } catch {
    return null
  }
}

/** Undefined until the file has arrived. */
let named: string | null | undefined

const update = startPage('tab', () => {
  if (named) return { spaceId: named }
  return { spaceId: null, why: named === null ? "This file doesn't point to a computer." : 'Loading…' }
})

orca.document!.onDidChange((file) => {
  named = spaceIn(file.content)
  update()
})
