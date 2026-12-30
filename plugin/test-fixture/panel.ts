import { NO_SELECTION, selectSpace } from '../src/ui/core/store.ts'
import { startPage } from './page.ts'

let selection = NO_SELECTION

startPage('panel', (snapshot) => {
  selection = selectSpace(snapshot, selection)
  return selection.shownId ? { spaceId: selection.shownId } : { spaceId: null, why: 'No computer to show.' }
})
