// What the card of one waiting approval says and which of its buttons are on. Pure.

import type { Approval, Space } from '../../../protocol.ts'
import { LOST_CONTACT, waitsUntil } from '../words.ts'
import * as words from './approval-words.ts'

/** A target of more characters than this is cut until the person asks for all of it. */
const LIMIT = 200
const HEAD = 120
const TAIL = 60

export type Answer = 'deny' | 'once' | 'session'

export type ApprovalCard = {
  /** All of what is asked: a change to any of it makes it another question. Never put on the page. */
  key: string
  id: string
  spaceId: string
  /** The computer's name, or null when the Snapshot does not have it. */
  computer: string | null
  title: string
  /** `1 of 3`, while more wait. */
  count: string | null
  credential: string
  /** `cut` is what stands for `text` until Show all. */
  target: { label: string; text: string; cut: { head: string; left: string; tail: string } | null }
  calls: string
  waits: string
  buttons: { answer: Answer; text: string; off: boolean }[]
  showAll: boolean
  session: string
  /** Why a button is off, when it is not for the answer on its way. */
  why: string | null
  /** What is said aloud once. */
  said: string
}

/** Counted and cut by whole characters, so never inside a surrogate pair. */
function cutOf(text: string): ApprovalCard['target']['cut'] {
  const characters = Array.from(text)
  if (characters.length <= LIMIT) return null
  return {
    head: characters.slice(0, HEAD).join(''),
    left: words.leftOut(characters.length - HEAD - TAIL),
    tail: characters.slice(-TAIL).join('')
  }
}

export function approvalCard(
  approval: Approval | null,
  { spaces, total, lost, pending, whole, locale }: {
    spaces: readonly Space[]
    /** How many wait, this one with them. */
    total: number
    lost: boolean
    /** The answer to this one on its way. */
    pending: Answer | null
    /** The `key` of the card whose whole text was last asked for. */
    whole: string | null
    locale: string
  }
): ApprovalCard | null {
  if (!approval) return null
  const { id, spaceId, agentLabel, credential, target, expiresAt } = approval
  const key = JSON.stringify([id, spaceId, agentLabel, credential.name, target.kind, target.text])
  const computer = spaces.find((space) => space.id === spaceId)?.name ?? null
  const cut = whole === key ? null : cutOf(target.text)
  const button = (answer: Answer, text: string, pendingText: string) => ({
    answer,
    text: pending === answer ? pendingText : text,
    off: lost || pending !== null || (answer !== 'deny' && cut !== null)
  })
  return {
    key,
    id,
    spaceId,
    computer,
    title: words.titleParts(computer).join(''),
    count: total > 1 ? words.countText(total) : null,
    credential: credential.name,
    target: { label: words.TARGETS[target.kind], text: target.text, cut },
    calls: agentLabel,
    waits: waitsUntil(expiresAt, locale),
    buttons: [
      button('deny', words.DENY, words.DENYING),
      button('once', words.ALLOW_ONCE, words.ALLOWING),
      button('session', words.ALLOW_SESSION, words.ALLOWING)
    ],
    showAll: cut !== null,
    session: words.sessionLine(target.kind),
    why: lost ? LOST_CONTACT : cut ? words.LOOK_FIRST : null,
    said: words.saidText(computer, credential.name)
  }
}
