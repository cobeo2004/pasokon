// The vault Snapshot: rev rises once for each change of the list or of leftOver.

import type { Vault } from '../../protocol.ts'
import type { Clock } from '../deps.ts'
import type { Workspaces } from '../workspaces/list.ts'
import type { IndexRow } from './index-format.ts'
import { credentialsList, leftOverOf, vaultView, type LeftOver, type VaultState } from './view.ts'

export type VaultSnapshot = {
  refresh(mode: VaultState, rows: IndexRow[], stopped: boolean): void
  snapshot(mode: VaultState): Vault
}

export function createVaultSnapshot({
  clock,
  workspaces,
  onChange
}: {
  clock: Clock
  workspaces: Workspaces
  onChange: () => void
}): VaultSnapshot {
  let rev = clock.now()
  let leftOver: LeftOver[] = []
  let lastSignature = JSON.stringify({ list: [], leftOver: [] })
  let lastMode: VaultState = 'starting'

  return {
    refresh(mode, rows, stopped) {
      if (stopped) return
      const list = mode === 'ok' ? credentialsList(rows) : []
      const left = mode === 'ok' ? leftOverOf(rows, workspaces.latest()) : []
      leftOver = left
      const signature = JSON.stringify({ list, leftOver: left })
      let changed = false
      if (signature !== lastSignature) {
        lastSignature = signature
        rev += 1
        changed = true
      }
      if (changed || mode !== lastMode) {
        lastMode = mode
        onChange()
      }
    },
    snapshot(mode) {
      return vaultView(
        mode,
        rev,
        mode === 'ok' ? leftOver.map((entry) => ({ ...entry })) : []
      )
    }
  }
}
