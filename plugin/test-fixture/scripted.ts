// What a test or a shot can have the fixture do next, for the sidebar's parts.

import type { ErrorCode, Failure } from '../src/protocol.ts'

export type ScriptedAct =
  /** Turns down the next `space.create`, `space.run` or start of a paused computer that is taken. */
  | { do: 'refuse'; code: ErrorCode; message: string }
  /** What `space.logs` answers from now on. */
  | { do: 'logs'; lines: string[]; truncated?: boolean }
  /** How the next connection to a remote computer goes: it takes `ms`, and fails with `trouble`. */
  | ({ do: 'connect' } & Connect)

export type Connect = { ms: number; trouble?: string }

const USUAL = { lines: ['desktop started', 'viewer attached'], truncated: false }

export function createScript() {
  let refusal: Failure | null = null
  let connect: Connect | null = null
  let logs = USUAL
  return {
    set(act: ScriptedAct): void {
      if (act.do === 'refuse') refusal = { code: act.code, message: act.message }
      else if (act.do === 'connect') connect = { ms: act.ms, trouble: act.trouble }
      else logs = { lines: act.lines, truncated: act.truncated ?? false }
    },
    /** The refusal that was waiting, which is then used up; null when there is none. */
    refusal(): Failure | null {
      const next = refusal
      refusal = null
      return next
    },
    /** How the connection now beginning goes, which is then used up; null when it works at once. */
    connection(): Connect | null {
      const next = connect
      connect = null
      return next
    },
    logs: () => logs,
    reset(): void {
      refusal = null
      connect = null
      logs = USUAL
    }
  }
}
