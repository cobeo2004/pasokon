// The only file of a surface that touches `orca`: requests with their time limits, what Orca posts
// and the tab's document, the settings, and the person's two asks of Orca itself.

import type { OrcaFrameApi, SaveAsOptions } from 'orca/frame'
import { PAGE_KEY_SECRET, type AgentAction, type Frame, type Snapshot, type ViewerEnd } from '../../../protocol.ts'
import type { Request } from '../../core/state/store.ts'

/**
 * Where the default 30 s is too long. Input that takes this long is as good as lost, and nothing
 * more goes until it is answered. The worker gives up on an open after 8 s. A heartbeat or a
 * `state.get` that takes this long is how a worker that stopped answering is noticed.
 *
 * `space.create` is longer than the default: a remote computer is checked first, and the worker can
 * take up to 55 s to answer. The page-key guard runs before that and can add about 4 s of the 60.
 */
const TIMEOUTS: Partial<Record<string, { timeoutMs: number }>> = {
  'state.get': { timeoutMs: 5_000 },
  'viewer.heartbeat': { timeoutMs: 5_000 },
  'viewer.input': { timeoutMs: 5_000 },
  'viewer.open': { timeoutMs: 10_000 },
  'space.create': { timeoutMs: 60_000 },
  // Each answers once accepted, in under 5 s; the rest comes with the Snapshot. The worker gives
  // the run 30 s and the port 40 s, so the page waits longer than both.
  'project.run': { timeoutMs: 35_000 },
  'project.output': { timeoutMs: 10_000 },
  'project.port': { timeoutMs: 45_000 },
  'credential.list': { timeoutMs: 10_000 },
  'credential.save': { timeoutMs: 10_000 },
  'credential.delete': { timeoutMs: 10_000 },
  'credential.answer': { timeoutMs: 10_000 },
  'credential.revoke': { timeoutMs: 10_000 },
  'credential.leftOver': { timeoutMs: 10_000 }
}

/** A read of the page key that takes longer is given up: the request it holds goes without one. */
const KEY_READ_MS = 2_000

/** A call of the secret store for a saved credential that takes longer than this is given up. */
const SECRET_MS = 5_000
/** All a failed one says. Orca's words may name the key or quote what it holds. */
const SECRETS_FAILED = "Orca's secret store did not answer."

export type Bridge = ReturnType<typeof createBridge>

export function createBridge(orca: OrcaFrameApi, setTimer: (run: () => void, ms: number) => () => void) {
  const plugin = orca.plugin as unknown as {
    request(name: string, input?: unknown, options?: { timeoutMs: number }): Promise<unknown>
  }
  const request = ((name: string, input?: unknown) => plugin.request(name, input, TIMEOUTS[name])) as Request

  /**
   * One call of the secret store, within `SECRET_MS`, which rejects only with `SECRETS_FAILED`.
   * `late`: it was given up, and then it worked.
   */
  function secret<T>(call: () => Promise<T>, late?: () => void): Promise<T> {
    return new Promise((resolve, reject) => {
      let over = false
      const failed = () => reject(new Error(SECRETS_FAILED))
      const cancel = setTimer(() => ((over = true), failed()), SECRET_MS)
      // Behind a `then`, so that a frame with no secrets fails the call and not the surface.
      Promise.resolve()
        .then(call)
        .then(
          (value) => (over ? late?.() : (cancel(), resolve(value))),
          () => (cancel(), failed())
        )
    })
  }

  return {
    request,
    // A saved credential's secrets: Show reads one, and a save writes and drops a draft.
    readSecret: (key: string) => secret(() => orca.secrets.get(key)),
    writeSecret: (key: string, text: string, late?: () => void) => secret(() => orca.secrets.set(key, text), late),
    deleteSecret: (key: string) => secret(() => orca.secrets.delete(key)),
    /** The page key. Null when there is none, the read fails or it takes too long. */
    readPageKey(): Promise<string | null> {
      return new Promise((resolve) => {
        const cancel = setTimer(() => resolve(null), KEY_READ_MS)
        const have = (value: string | null) => {
          cancel()
          resolve(value || null)
        }
        // Behind a `then`, so that a frame with no secrets fails the read and not the surface.
        Promise.resolve()
          .then(() => orca.secrets.get(PAGE_KEY_SECRET))
          .then(have, () => have(null))
      })
    },
    /** Orca's UI language. */
    get locale() {
      return orca.locale
    },
    /** What the worker posts. */
    onPosts(handlers: {
      state: (snapshot: Snapshot) => void
      frame: (frame: Frame) => void
      ended: (event: { viewerId: string; why: ViewerEnd; message: string }) => void
      agent: (event: { viewerId: string; actions: AgentAction[] }) => void
    }): { dispose(): void }[] {
      return [
        orca.plugin.on('state.changed', handlers.state),
        orca.plugin.on('viewer.frame', handlers.frame),
        orca.plugin.on('viewer.ended', handlers.ended),
        orca.plugin.on('viewer.agent', handlers.agent)
      ]
    },
    /** The tab's document, now and as it changes. Null where Orca gives the frame none. */
    onFile(changed: (file: string | null) => void): { dispose(): void } | null {
      if (!orca.document) return null
      return orca.document.onDidChange((next) => changed(next.content.kind === 'text' ? next.content.text : null))
    },
    setting: (key: string) => orca.settings.get(key),
    onSettings: (changed: () => void) => orca.settings.onDidChange(changed),

    /** Nothing is awaited first: Orca refuses a call that no longer comes from the person's press. */
    openExternal(url: string) {
      return orca.shell ? orca.shell.openExternal(url) : Promise.reject(new Error('not_supported'))
    },
    saveFile(options: SaveAsOptions) {
      return orca.files ? orca.files.saveAs(options) : Promise.reject(new Error('not_supported'))
    }
  }
}
