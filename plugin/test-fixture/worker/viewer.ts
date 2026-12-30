// The `viewer.*` requests.

import { LIMITS } from '../../src/protocol.ts'
import { done, errorText, fail } from '../../src/ui/core/result.ts'
import type { Answer } from './requests.ts'
import { gone, stale, unknown, type State, type Time } from './state.ts'
import type { Streams } from './stream.ts'

export function registerViewer(answer: Answer, state: State, streams: Streams, time: Time) {
  let opened = 0
  let rateLimits = 0
  let retryAfterMs = 0

  // Nothing here waits, so the slot is checked and claimed in one step: a viewer is live from then on.
  answer('viewer.open', ({ spaceId, profile, codecs, takeOver }, { panel }) => {
    const space = state.find(spaceId)
    if (!space) return unknown()
    if (space.status.kind !== 'running') return fail('space_not_running', errorText('space_not_running'))
    // A surface's open always replaces its own viewer, and it is not told: it asked.
    if (streams.current()?.panel === panel.id) streams.stop()
    const viewer = streams.current()
    const silent = viewer !== null && time.now() - viewer.heardAt >= LIMITS.viewerSilenceMs
    if (viewer && !silent && !takeOver) return fail('viewer_elsewhere', errorText('viewer_elsewhere'))
    streams.end(silent ? 'timed_out' : 'displaced')
    const id = `fixture-viewer-${++opened}`
    streams.open({ id, spaceId, panel: panel.id, profile, codecs, epoch: 1, seq: 0, next: 0, heardAt: time.now() })
    return done({ viewerId: id })
  })

  answer('viewer.setProfile', ({ viewerId, profile }) => {
    if (streams.current()?.id !== viewerId) return gone()
    streams.setProfile(profile)
    return done(null)
  })

  answer('viewer.heartbeat', ({ viewerId, needKey }) => {
    const viewer = streams.current()
    const live = viewer !== null && viewer.id === viewerId
    if (live) streams.heard(needKey)
    return { rev: state.snapshot.rev, viewer: live ? ('live' as const) : ('gone' as const) }
  })

  answer('viewer.close', ({ viewerId }) => {
    if (streams.current()?.id === viewerId) streams.stop()
    return done(null)
  })

  answer('viewer.input', ({ viewerId, epoch }) => {
    if (rateLimits > 0) {
      rateLimits--
      throw Object.assign(new Error('Too many calls.'), { code: 'rate_limited', retryAfterMs })
    }
    const viewer = streams.current()
    if (viewer?.id !== viewerId) return gone()
    if (state.takeStale()) return stale()
    const lease = state.find(viewer.spaceId)?.lease
    return lease?.owner === 'human' && lease.epoch === epoch ? done(null) : stale()
  })

  return {
    /** The next `times` inputs are refused for the rate limit. */
    rateLimit(times: number, ms: number): void {
      rateLimits = times
      retryAfterMs = ms
    },
    /** No input is refused for it any more. */
    clearRateLimit(): void {
      rateLimits = 0
    }
  }
}
