// Where the word beside the agent's pointer goes. Pure; everything is in pixels inside the picture.

import type { Size } from '../input/geometry.ts'
import type { Point } from './agent-model.ts'

/** From the point to the word's near corner. */
const RIGHT = 16
const BELOW = 18
/** The word is never nearer an edge than this. */
const INSET = 4
/** From the lower left corner, when there is no point. */
const CORNER = 8

/** `at`, held inside; where the word is longer than the room, its start is what stays. */
const within = (at: number, length: number, room: number) => Math.max(INSET, Math.min(at, room - INSET - length))

export function pillPlace(point: Point | null, picture: Size, pill: Size): { left: number; top: number } {
  if (!point) {
    return {
      left: within(CORNER, pill.width, picture.width),
      top: within(picture.height - CORNER - pill.height, pill.height, picture.height)
    }
  }
  const right = point.x + RIGHT
  const below = point.y + BELOW
  const left = right + pill.width > picture.width ? point.x - RIGHT - pill.width : right
  const top = below + pill.height > picture.height ? point.y - BELOW - pill.height : below
  return { left: within(left, pill.width, picture.width), top: within(top, pill.height, picture.height) }
}
