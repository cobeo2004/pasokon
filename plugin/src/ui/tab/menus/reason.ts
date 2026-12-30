// Why something that types on the computer, or copies to or from it, cannot run now. Pure.

export const LOST_CONTACT = 'Lost contact'
const NOT_READY = "pasokon isn't ready"
const TAKE_CONTROL_FIRST = 'Take control first'

export type Reach = { controlling: boolean; lost: boolean; ready: boolean }

/** Null when it can. */
export function whyNot({ controlling, lost, ready }: Reach): string | null {
  if (lost) return LOST_CONTACT
  if (!ready) return NOT_READY
  return controlling ? null : TAKE_CONTROL_FIRST
}
