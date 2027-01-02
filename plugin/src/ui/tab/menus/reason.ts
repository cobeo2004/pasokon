// Why something that types on the computer, or copies to or from it, cannot run now. `reachOf` reads
// the live surface; `whyNot` only what it is given.

import type { Surface } from '../../view/surface/surface.ts'
import { HANDING_BACK, LOST_CONTACT, NOT_READY_WHY } from '../../view/words.ts'

const TAKE_CONTROL_FIRST = 'Take control first'
const NOT_LIVE = "The picture isn't live here"

export type Reach = { controlling: boolean; lost: boolean; ready: boolean; handing: boolean }

/** What the surface knows now that bears on it. */
export const reachOf = (surface: Surface): Reach => ({
  controlling: surface.controlling,
  lost: surface.store.lost,
  ready: surface.ready,
  handing: surface.busy === 'handing'
})

/** Null when it can. `holds` when the person has control, whether or not anything can be sent. */
export function whyNot({ controlling, lost, ready, handing, holds }: Reach & { holds: boolean }): string | null {
  if (lost) return LOST_CONTACT
  if (!ready) return NOT_READY_WHY
  if (controlling) return null
  if (!holds) return TAKE_CONTROL_FIRST
  return handing ? HANDING_BACK : NOT_LIVE
}
