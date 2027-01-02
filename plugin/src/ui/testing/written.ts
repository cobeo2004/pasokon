// Catches what a test's code writes to the console or to web storage.

const METHODS = ['log', 'info', 'warn', 'error', 'debug', 'trace', 'dir', 'table'] as const

/** Runs `run` and returns every line written to the console or to web storage meanwhile. */
export async function written(run: () => Promise<void>): Promise<string[]> {
  const lines: string[] = []
  const note = (...parts: unknown[]) =>
    void lines.push(parts.map((p) => (p instanceof Error ? String(p.stack) : (JSON.stringify(p) ?? String(p)))).join(' '))
  const console_ = METHODS.map((name) => [name, console[name]] as const)
  const storages = ['localStorage', 'sessionStorage'].map(
    (name) => [name, Object.getOwnPropertyDescriptor(globalThis, name)] as const
  )
  for (const name of METHODS) console[name] = note
  for (const [name] of storages) {
    Object.defineProperty(globalThis, name, {
      configurable: true,
      value: { setItem: note, getItem: () => null, removeItem() {} }
    })
  }
  try {
    await run()
  } finally {
    for (const [name, method] of console_) console[name] = method
    for (const [name, before] of storages) {
      if (before) Object.defineProperty(globalThis, name, before)
      else Reflect.deleteProperty(globalThis, name)
    }
  }
  return lines
}
