// Notifies once per request epoch and keeps the status bar item showing whether someone is needed.

import type { OrcaWorkerApi } from 'orca/worker'
import type { Space } from '../protocol.ts'

const STATUS_ID = 'pasokon'
const NORMAL_TEXT = 'Pasokon'
const NEEDS_TEXT = 'Pasokon: needs you'

export type Attention = {
  update(spaces: readonly Space[]): void
  stop(): void
}

export function createAttention(orca: OrcaWorkerApi): Attention {
  const notified = new Map<string, number>()
  let needsYou = false
  let stopped = false

  const call = (method: 'notifications.show' | 'statusBar.update', params: unknown): void => {
    void orca.host
      .call(method, params as never)
      .catch(() => {
        // Orca may refuse a notification or a status bar update; nothing else changes.
      })
  }

  return {
    update(spaces) {
      if (stopped) return
      let waiting = false
      for (const space of spaces) {
        if (space.lease.owner !== 'agent_requested_human') continue
        waiting = true
        if (notified.get(space.id) === space.lease.epoch) continue
        notified.set(space.id, space.lease.epoch)
        call('notifications.show', {
          title: 'Pasokon',
          body: `An agent needs you on ${space.name}.`
        })
      }
      if (waiting !== needsYou) {
        needsYou = waiting
        call(
          'statusBar.update',
          waiting
            ? { id: STATUS_ID, text: NEEDS_TEXT, tone: 'warning' }
            : { id: STATUS_ID, text: NORMAL_TEXT, tone: 'neutral' }
        )
      }
    },
    stop() {
      stopped = true
    }
  }
}
