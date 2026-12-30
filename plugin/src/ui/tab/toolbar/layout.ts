// Where the Clipboard and Send keys items go: under their own buttons, or in More when the frame is
// narrow. One list of each, so the two layouts cannot differ. Pure.

import type { MenuItem } from '../../view/elements/menu.ts'

/** Under 720 px there is no room for three buttons beside the name. */
export const NARROW = '(width < 720px)'

export type Arranged = {
  /** A menu's items, or null when its button is hidden. */
  clipboard: MenuItem[] | null
  sendKeys: MenuItem[] | null
  /** What goes into More, above its own items. */
  lead: MenuItem[]
}

export function arrange(
  narrow: boolean,
  { clipboard, sendKeys }: { clipboard: MenuItem[]; sendKeys: MenuItem[] }
): Arranged {
  if (narrow) return { clipboard: null, sendKeys: null, lead: [...clipboard, ...sendKeys] }
  return { clipboard: clipboard.length ? clipboard : null, sendKeys: sendKeys.length ? sendKeys : null, lead: [] }
}
