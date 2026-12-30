// Stands in for Orca: the fixture's worker on one side, `orca` in the page on the other.

import activate from '../worker.ts'

/** One fixture worker for one page, with that page as its only surface. */
export function startWorker(kind, post) {
  const handlers = new Map()
  const timers = new Set()
  const panel = { id: `preview-${kind}`, surface: kind === 'tab' ? 'editor' : 'panel', contributionId: kind }
  const orca = {
    panels: {
      handle: (name, run) => handlers.set(name, run),
      post(event, payload, options) {
        if (!options?.panel || options.panel === panel.id) post(event, payload)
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
  return {
    async request(name, input) {
      const handler = handlers.get(name)
      if (!handler) throw Object.assign(new Error(`No handler for ${name}.`), { code: 'unknown_method' })
      const answer = await handler(input, { panel, signal: new AbortController().signal })
      return structuredClone(answer ?? null)
    },
    stop() {
      for (const timer of timers) clearTimeout(timer)
      timers.clear()
    }
  }
}

/** Runs in the page before its own scripts. Requests and posts go through the DevTools connection. */
export function standIn(file) {
  const waiting = new Map()
  const handlers = new Map()
  let next = 0
  let fileChanged = () => {}
  const tell = (message) => window.pkBridge(JSON.stringify(message))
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
      request(name, input, options) {
        return new Promise((resolve, reject) => {
          const id = ++next
          const timer = setTimeout(() => {
            waiting.delete(id)
            reject(Object.assign(new Error('Timed out.'), { code: 'timeout' }))
          }, options?.timeoutMs ?? 30_000)
          waiting.set(id, { resolve, reject, timer })
          tell({ id, name, input })
        })
      },
      on(event, handler) {
        handlers.set(event, (handlers.get(event) ?? new Set()).add(handler))
        return { dispose: () => handlers.get(event).delete(handler) }
      }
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
