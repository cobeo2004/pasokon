// The `space.*`, `orphan.run` and `lease.*` requests.

import type { Failure, Space } from '../../src/protocol.ts'
import { done, fail } from '../../src/ui/core/result.ts'
import { SCENARIOS } from '../scenarios.ts'
import type { Answer } from './requests.ts'
import { AT_LIMIT, isUp, stale, unknown, type State, type Time } from './state.ts'
import type { Streams } from './stream.ts'

export function registerSpaces(answer: Answer, state: State, streams: Streams, time: Time): void {
  /** The number of the last computer made. It only goes up, so no two computers share an id. */
  let made = 0

  answer('space.create', ({ name, workspaceId, source }) => {
    const no = state.refused()
    if (no) return no
    if (state.full(source.kind)) return fail('space_limit_reached', AT_LIMIT)
    made = Math.max(made, state.snapshot.spaces.length) + 1
    const id = `new-${made}`
    state.add({
      id,
      name,
      backend: source.kind,
      guest: 'linux',
      workspace: workspaceId ? { id: workspaceId, name: state.snapshot.focused?.name ?? workspaceId } : null,
      removedWorkspace: null,
      status: { kind: 'busy', op: 'creating' },
      lease: { owner: 'agent', epoch: 1, agent: null },
      lastActiveAt: time.now(),
      can: { teleport: false, clipboard: true, externalViewer: true, reset: true, suspend: true }
    })
    state.publish()
    return done({ spaceId: id })
  })

  answer('space.run', ({ spaceId, op }) => {
    const space = state.find(spaceId)
    if (!space) return unknown()
    const no = state.refused()
    if (no) return no
    if ((op === 'start' || op === 'resume' || op === 'restart' || op === 'reset') && !isUp(space) && state.full(space.backend))
      return fail('space_limit_reached', AT_LIMIT)
    if (op === 'delete') state.remove(space)
    else if (op === 'keep') space.removedWorkspace = null
    else if (op === 'suspend') space.status = { kind: 'suspended', why: 'person' }
    else if (op === 'stop') space.status = { kind: 'stopped' }
    else space.status = { kind: 'running' }
    streams.watchable()
    state.publish()
    return done(null)
  })

  answer('space.logs', () => done(state.script.logs()))

  answer('orphan.run', ({ runtimeId, op }) => {
    const orphan = state.orphan(runtimeId)
    if (!orphan) return unknown()
    let spaceId: string | null = null
    if (op === 'stop') orphan.running = false
    else {
      state.forget(orphan)
      if (op === 'reattach') {
        spaceId = `reattached-${runtimeId}`
        state.add({
          ...structuredClone<Space>(SCENARIOS.suspended.spaces[0]!),
          id: spaceId,
          name: orphan.label,
          workspace: null,
          status: orphan.running ? { kind: 'running' } : { kind: 'stopped' }
        })
      }
    }
    state.publish()
    return done({ spaceId })
  })

  answer('lease.take', ({ spaceId }) => {
    const space = state.find(spaceId)
    if (!space) return unknown()
    const lease = space.lease
    if (lease.owner !== 'human') {
      const request =
        lease.owner === 'agent_requested_human'
          ? { agentLabel: lease.agent.label, reason: lease.reason, waiting: true }
          : null
      space.lease = { owner: 'human', epoch: lease.epoch + 1, since: time.now(), request }
      state.publish()
    }
    // Taking a paused computer also starts it. A refused start leaves the person in control of it.
    let startError: Failure | null = null
    if (space.status.kind === 'suspended') {
      startError = state.script.refusal() ?? (state.full(space.backend) ? { code: 'space_limit_reached', message: AT_LIMIT } : null)
      if (!startError) {
        space.status = { kind: 'running' }
        state.publish()
      }
    }
    return done(startError ? { lease: space.lease, startError } : { lease: space.lease })
  })

  answer('lease.handBack', ({ spaceId, epoch }) => {
    const space = state.find(spaceId)
    if (!space) return unknown()
    if (state.takeStale()) return stale()
    if (space.lease.owner === 'agent' || space.lease.epoch !== epoch) return stale()
    space.lease = { owner: 'agent', epoch: epoch + 1, agent: null }
    state.publish()
    return done({ lease: space.lease })
  })
}
