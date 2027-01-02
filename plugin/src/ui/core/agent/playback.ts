// Plays one post of the agent's actions: the first at once, the rest spaced as they happened.

import type { AgentAction } from '../../../protocol.ts'
import { stepOf, type Step } from './agent-model.ts'

/** A post takes no longer than this to play. */
const LONGEST_MS = 400

export function createPlayback({
  setTimer,
  show,
  clear
}: {
  setTimer: (run: () => void, ms: number) => () => void
  show: (step: Step) => void
  clear: () => void
}) {
  let cancels: (() => void)[] = []
  /** The last step of the post playing, until it has been shown. */
  let unshown: Step | null = null

  function stop(): void {
    for (const cancel of cancels) cancel()
    cancels = []
    unshown = null
  }

  return {
    stop,
    /** An empty list clears. */
    play(actions: readonly AgentAction[]): void {
      const skipped = unshown
      stop()
      if (actions.length === 0) return clear()
      // Where the post being played would have ended, with no ring for what is already past. A drag
      // not yet shown is not drawn from its start: the pointer goes to its end.
      if (skipped) show({ ...skipped, point: skipped.line?.to ?? skipped.point, line: null, rings: 0 })

      const steps = actions.flatMap((action) => {
        const step = stepOf(action)
        return step ? [{ step, at: action.at }] : []
      })
      // An `at` that goes back, or is no number, is no gap.
      const gaps = steps.map(({ at }, i) => (i > 0 && at - steps[i - 1]!.at > 0 ? at - steps[i - 1]!.at : 0))
      const total = gaps.reduce((sum, gap) => sum + gap, 0)
      const squeeze = total > LONGEST_MS ? LONGEST_MS / total : 1

      let after = 0
      steps.forEach(({ step }, i) => {
        if (i === 0) return show(step)
        after += gaps[i]!
        const last = i === steps.length - 1
        if (last) unshown = step
        cancels.push(
          setTimer(() => {
            if (last) unshown = null
            show(step)
          }, after * squeeze)
        )
      })
    }
  }
}
