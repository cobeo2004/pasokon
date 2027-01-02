// The stand-in's questions and session approvals: one is asked by an act, and ends as pasokon ends it,
// by an answer, by its time, by Take Control of its computer, or by a save or delete of its credential.

import type { Approval, Credential, Result } from '../../src/protocol.ts'
import { done, errorText, fail } from '../../src/ui/core/result.ts'
import { unknown, type State, type Time } from './state.ts'

export type ApprovalAct =
  | { do: 'approval'; spaceId: string; credentialId?: string; label?: string; target?: string; lastsMs?: number }
  | { do: 'approval_end'; id: string }

type Given = { approvalId: string; answer: 'once' | 'session' | 'deny' }

const LASTS_MS = 5 * 60_000
const ended = () => fail<never>('approval_ended', errorText('approval_ended'))

/** What a question asks the use for, where an act does not say. */
function usual({ what }: Credential): Approval['target'] {
  if (what.kind === 'login') return { kind: 'origin', text: what.allowedOrigins[0]! }
  if (what.kind === 'api_key') return { kind: 'host', text: what.allowedHosts[0]! }
  return { kind: 'command', text: 'npm test' }
}

export function createApprovals(state: State, time: Time) {
  /** The credential of each session approval given here. */
  let granted: string[] = []
  /** Stops the clock of each question an act asked. */
  const clocks = new Map<string, () => void>()

  /** Takes out the questions `which` names, without publishing, and says whether there was one. */
  function drop(which: (approval: Approval) => boolean): boolean {
    const vault = state.snapshot.vault
    const going = vault?.approvals.filter(which) ?? []
    for (const { id } of going) {
      clocks.get(id)?.()
      clocks.delete(id)
    }
    if (going.length) vault!.approvals = vault!.approvals.filter((a) => !going.includes(a))
    return going.length > 0
  }

  function end(id: string): boolean {
    const was = drop((a) => a.id === id)
    if (was) state.publish()
    return was
  }

  function ask({ spaceId, credentialId, label = 'Claude', target, lastsMs = LASTS_MS }: Extract<ApprovalAct, { do: 'approval' }>): Result {
    const vault = state.snapshot.vault
    if (!state.find(spaceId)) return unknown()
    const saved = state.credentials.find((c) => credentialId === undefined || c.id === credentialId)
    if (!vault || !saved) return fail('credential_not_found', errorText('credential_not_found'))
    const id = crypto.randomUUID().replaceAll('-', '')
    const { kind } = usual(saved)
    vault.approvals.push({
      id,
      spaceId,
      agentLabel: label,
      credential: { id: saved.id, name: saved.name, kind: saved.what.kind },
      target: { kind, text: target ?? usual(saved).text },
      askedAt: time.now(),
      expiresAt: time.now() + lastsMs
    })
    clocks.set(id, time.setTimer(() => void end(id), lastsMs))
    state.publish()
    return done(null)
  }

  function stop(): void {
    for (const cancel of clocks.values()) cancel()
    clocks.clear()
    granted = []
  }

  return {
    /** Another scenario, or the worker stopping: no clock runs on, and no grant is remembered. */
    stop,
    act(act: ApprovalAct): Result {
      if (act.do === 'approval') return ask(act)
      return end(act.id) ? done(null) : ended()
    },
    answer({ approvalId, answer }: Given): Result {
      const held = state.snapshot.vault!.approvals.find((a) => a.id === approvalId)
      if (!held) return ended()
      if (answer === 'session') {
        state.snapshot.vault!.grants++
        granted.push(held.credential.id)
      }
      end(approvalId)
      return done(null)
    },
    revoke(): Result {
      state.snapshot.vault!.grants = 0
      granted = []
      state.publish()
      return done(null)
    },
    /** The person takes this computer: its questions end. The caller publishes. */
    taken(spaceId: string): void {
      drop((a) => a.spaceId === spaceId)
    },
    /** A save or delete of a credential ends its question and its session approvals. The caller publishes. */
    forget(credentialId: string): void {
      const vault = state.snapshot.vault
      drop((a) => a.credential.id === credentialId)
      const theirs = granted.filter((id) => id === credentialId).length
      if (vault) vault.grants = Math.max(0, vault.grants - theirs)
      granted = granted.filter((id) => id !== credentialId)
    }
  }
}

export type Approvals = ReturnType<typeof createApprovals>
