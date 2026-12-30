// The full tab of a `.pasokon` file, which names one Space: {"version":1,"spaceId":"app"}.

import { startPage } from './page.ts'

const SPACE_ID = /^[a-z0-9][a-z0-9-]{0,63}$/

function spaceIn(text: string | null | undefined): string | null {
  if (!text) return null
  try {
    const { version, spaceId } = JSON.parse(text)
    return version === 1 && typeof spaceId === 'string' && SPACE_ID.test(spaceId) ? spaceId : null
  } catch {
    return null
  }
}

startPage(
  'tab',
  (_snapshot, _selection, file) => ({ shownId: spaceIn(file), picked: null }),
  (file) => {
    if (file === undefined) return 'Loading…'
    return spaceIn(file) ? 'This computer no longer exists.' : "This file doesn't point to a computer."
  }
)
