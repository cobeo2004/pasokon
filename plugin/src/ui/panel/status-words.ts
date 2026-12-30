// The words a Space's backend and status go by in the sidebar (ui-plan section 8). Pure.

import type { Backend, SpaceStatus } from '../../protocol.ts'
import { busyText } from '../view/words.ts'

const BACKENDS: Record<Backend, string> = { docker: 'Docker', remote: 'Remote', lume: 'Lume' }

export const backendWord = (backend: Backend): string => BACKENDS[backend]

export function statusWord(status: SpaceStatus): string {
  switch (status.kind) {
    case 'running':
      return 'Running'
    case 'suspended':
      return 'Paused'
    case 'stopped':
      return 'Off'
    case 'failed':
      return 'Failed'
    case 'busy':
      return busyText(status.op)
  }
}
