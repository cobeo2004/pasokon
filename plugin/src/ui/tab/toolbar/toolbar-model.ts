// What the toolbar says of the Space (ui-plan section 6). Pure.

import type { Space, SpaceStatus } from '../../../protocol.ts'
import { statusWord } from '../../view/space/status-words.ts'

export type Title = {
  name: string
  status: string
  /** What the dot beside the word is drawn by. The word says the same. */
  tone: SpaceStatus['kind']
}

export const titleModel = ({ name, status, backend }: Space): Title => ({
  name,
  status: statusWord(status, backend),
  tone: status.kind
})
