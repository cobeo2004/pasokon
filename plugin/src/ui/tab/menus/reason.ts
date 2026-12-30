// Why something that types on the computer, or copies to or from it, cannot run now. Pure.

export const LOST_CONTACT = 'Lost contact'
const TAKE_CONTROL_FIRST = 'Take control first'

/** Null when it can. */
export function whyNot({ controlling, lost }: { controlling: boolean; lost: boolean }): string | null {
  if (lost) return LOST_CONTACT
  return controlling ? null : TAKE_CONTROL_FIRST
}
