// Which profile the viewer should have, and asking the worker for it.

import type { Profile, Space } from '../../../protocol.ts'
import type { Request } from '../state/store.ts'
import type { Viewer } from './viewer.ts'

export const HIDDEN_MS = 2_000
const LEFT_ALONE_MS = 5 * 60_000
const PROFILE_AGAIN_MS = 2_000

export function createProfile({
  request,
  now,
  surface,
  current,
  viewed,
  hiddenAt,
  onAccepted
}: {
  request: Request
  now: () => number
  surface: 'panel' | 'tab'
  /** The viewer now held. */
  current: () => Viewer | null
  /** The Space watched, as the Snapshot has it. */
  viewed: () => Space | undefined
  /** When the surface was hidden; null while it shows. */
  hiddenAt: () => number | null
  /** The worker has taken a change for the viewer now held. */
  onAccepted: (viewer: Viewer) => void
}) {
  let usedAt = now()

  function wanted(): Profile {
    const since = hiddenAt()
    const hidden = since !== null && now() - since >= HIDDEN_MS
    const leftAlone = surface === 'panel' && viewed()?.lease.owner !== 'human' && now() - usedAt >= LEFT_ALONE_MS
    return hidden || leftAlone ? 'idle' : surface
  }

  function sync(): void {
    const mine = current()
    if (!mine?.id) return
    const want = wanted()
    if (want === mine.profile || now() < mine.profileAt) return
    mine.profile = want
    mine.asking++
    const refused = () => {
      mine.asking--
      if (mine.profile !== want && mine.asking > 0) return
      mine.profile = mine.accepted // so a later tick tries again
      mine.profileAt = now() + PROFILE_AGAIN_MS
    }
    request('viewer.setProfile', { viewerId: mine.id, profile: want }).then((answer) => {
      if (!answer.ok) return refused()
      mine.asking--
      mine.accepted = want
      // With nothing else on its way the worker holds this, whatever was asked since and refused.
      if (mine.asking === 0) mine.profile = want
      if (current() !== mine) return
      // The encoder restarts at another size, so the picture gets its full time again. A refusal
      // must not do this, or refusals would hide a dead picture for ever.
      onAccepted(mine)
    }, () => {
      mine.accepted = null // it may have been done: ask again whatever is wanted
      refused()
    })
  }

  return {
    wanted,
    sync,
    /** The person did something: the panel is not left alone. */
    used(): void {
      usedAt = now()
    }
  }
}
