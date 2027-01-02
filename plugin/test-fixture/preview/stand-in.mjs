// Stands in for Orca: the fixture's worker on one side, `orca` in the page on the other.

import activate from '../worker.ts'

/** The plugin's encrypted secrets, in memory: one store for a stand-in worker and its page. */
function secretsStore() {
  const kept = new Map()
  let readable = true
  return {
    async get(key) {
      if (!readable) throw Object.assign(new Error('Orca could not use its secrets.'), { code: 'action_failed' })
      return kept.get(key) ?? null
    },
    async set(key, value) {
      kept.set(key, value)
    },
    async delete(key) {
      kept.delete(key)
    },
    /** A Mac that cannot encrypt, for the `no_secrets` act. Orca has no such call. */
    fail() {
      readable = false
    },
    now: (key) => kept.get(key)
  }
}

/** One fixture worker for one page, and for any that `join` it as a second Orca window would. */
export function startWorker(kind, post) {
  const handlers = new Map()
  const timers = new Set()
  const surfaces = new Set()
  const secrets = secretsStore()
  const orca = {
    secrets,
    panels: {
      handle: (name, run) => handlers.set(name, run),
      post(event, payload, options) {
        for (const surface of surfaces) {
          if (!options?.panel || options.panel === surface.panel.id) surface.post(event, payload)
        }
      }
    }
  }
  activate(orca, {
    now: () => Date.now(),
    setTimer(run, ms) {
      const timer = setTimeout(() => {
        timers.delete(timer)
        run()
      }, ms)
      timers.add(timer)
      return () => {
        clearTimeout(timer)
        timers.delete(timer)
      }
    }
  })
  /** One page's side of the worker. The first page stops the worker; one that joined only leaves. */
  function attach(kind, post, number) {
    const id = `preview-${kind}${number || ''}`
    const surface = { panel: { id, surface: kind === 'tab' ? 'editor' : 'panel', contributionId: kind }, post }
    surfaces.add(surface)
    return {
      async request(name, input) {
        const handler = handlers.get(name)
        if (!handler) throw Object.assign(new Error(`No handler for ${name}.`), { code: 'unknown_method' })
        const answer = await handler(input, { panel: surface.panel, signal: new AbortController().signal })
        return structuredClone(answer ?? null)
      },
      /** The page's own calls of `orca.secrets`. */
      secrets: (method, key, value) => secrets[method](key, value),
      /** The input with the key a page would send, for what a test asks by hand. */
      withKey: (input) => input && { ...input, pageKey: secrets.now('pageKey') },
      join: (kind, post) => attach(kind, post, surfaces.size + 1),
      stop() {
        surfaces.delete(surface)
        if (number) return
        for (const timer of timers) clearTimeout(timer)
        timers.clear()
      }
    }
  }
  return attach(kind, post, 0)
}

/** Runs in the page before its own scripts. Requests and posts go through the DevTools connection. */
export function standIn(file) {
  const waiting = new Map()
  const handlers = new Map()
  let next = 0
  let fileChanged = () => {}
  const tell = (message) => window.pkBridge(JSON.stringify(message))
  /** Sends a message to the Node side and answers with its reply. */
  const ask = (message, ms = 30_000) =>
    new Promise((resolve, reject) => {
      const id = ++next
      const timer = setTimeout(() => {
        waiting.delete(id)
        reject(Object.assign(new Error('Timed out.'), { code: 'timeout' }))
      }, ms)
      waiting.set(id, { resolve, reject, timer })
      tell({ id, ...message })
    })
  window.__pk = {
    reply(id, ok, value) {
      const found = waiting.get(id)
      if (!found) return
      waiting.delete(id)
      clearTimeout(found.timer)
      if (ok) found.resolve(value)
      else found.reject(Object.assign(new Error(value.message), value))
    },
    post(event, payload) {
      for (const handler of handlers.get(event) ?? []) handler(payload)
    },
    file(text) {
      fileChanged({ content: { kind: 'text', text } })
    }
  }
  window.orca = {
    locale: 'en-AU',
    plugin: {
      request: (name, input, options) => ask({ name, input }, options?.timeoutMs),
      on(event, handler) {
        handlers.set(event, (handlers.get(event) ?? new Set()).add(handler))
        return { dispose: () => handlers.get(event).delete(handler) }
      }
    },
    secrets: {
      get: (key) => ask({ secret: 'get', key }),
      set: (key, value) => ask({ secret: 'set', key, value }),
      delete: (key) => ask({ secret: 'delete', key })
    },
    // The fixture has no settings capability.
    settings: {
      get: () => Promise.reject(Object.assign(new Error('Not granted.'), { code: 'capability_denied' })),
      onDidChange: () => ({ dispose() {} })
    },
    shell: {
      openExternal(url) {
        tell({ note: 'openExternal', detail: url })
        return Promise.resolve({ opened: true })
      }
    },
    files: {
      saveAs({ suggestedName, mimeType, data }) {
        tell({ note: 'saveAs', detail: { suggestedName, mimeType, data } })
        return Promise.resolve({ status: 'saved' })
      }
    },
    document: {
      onDidChange(handler) {
        fileChanged = handler
        setTimeout(() => handler({ content: { kind: 'text', text: file } }), 0)
        return { dispose() {} }
      }
    }
  }
}
