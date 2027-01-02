// Just enough of a document to drive the views in Node: a tree, focus, listeners and a click. It has
// no layout and no styles; what only a browser can show is covered by the page checks. Sizes are 0
// unless a test gives an element its own.

type Listener = (event: FakeEvent) => void
export type FakeEvent = {
  type: string
  target: FakeElement
  key?: string
  defaultPrevented: boolean
  preventDefault(): void
  stopPropagation(): void
}

export class FakeElement {
  [property: string]: unknown
  readonly tagName: string
  readonly ownerDocument: ReturnType<typeof fakeDocument>
  parent: FakeElement | null = null
  children: FakeElement[] = []
  className = ''
  hidden = false
  dataset: Record<string, string> = {}
  style: Record<string, string> = {}
  offsetWidth = 0
  offsetHeight = 0
  private own = ''
  private attributes = new Map<string, string>()
  private listeners = new Map<string, Set<Listener>>()
  /** Those that hear an event on its way down. */
  private capturing = new Map<string, Set<Listener>>()

  constructor(tagName: string, ownerDocument: ReturnType<typeof fakeDocument>) {
    this.tagName = tagName
    this.ownerDocument = ownerDocument
  }

  get textContent(): string {
    return this.own + this.children.map((child) => child.textContent).join('')
  }
  set textContent(text: string) {
    for (const child of this.children) child.parent = null
    this.children = []
    this.own = text
  }

  append(...nodes: (FakeElement | string)[]): void {
    for (const node of nodes) {
      if (typeof node === 'string') this.own += node
      else this.insertBefore(node, null)
    }
  }
  insertBefore(node: FakeElement, before: FakeElement | null): void {
    node.remove()
    node.parent = this
    this.children.splice(before ? this.children.indexOf(before) : this.children.length, 0, node)
  }
  remove(): void {
    this.parent?.children.splice(this.parent.children.indexOf(this), 1)
    this.parent = null
  }
  replaceWith(node: FakeElement): void {
    this.parent?.insertBefore(node, this)
    this.remove()
    if (this.ownerDocument.activeElement === this) this.ownerDocument.activeElement = this.ownerDocument.body
  }
  replaceChildren(...nodes: (FakeElement | string)[]): void {
    this.textContent = ''
    this.append(...nodes)
  }
  readonly classList = {
    toggle: (name: string, on: boolean) => {
      const names = new Set(this.className.split(' ').filter(Boolean))
      names[on ? 'add' : 'delete'](name)
      this.className = [...names].join(' ')
    }
  }
  get parentElement(): FakeElement | null {
    return this.parent
  }
  get lastElementChild(): FakeElement | null {
    return this.children.at(-1) ?? null
  }
  contains(node: FakeElement | null): boolean {
    for (; node; node = node.parent) if (node === this) return true
    return false
  }
  get isConnected(): boolean {
    return this.ownerDocument.body.contains(this)
  }

  setAttribute(name: string, value: string): void {
    this.attributes.set(name, value)
  }
  getAttribute(name: string): string | null {
    return this.attributes.get(name) ?? null
  }
  removeAttribute(name: string): void {
    this.attributes.delete(name)
  }

  addEventListener(type: string, listener: Listener, capture?: boolean): void {
    const kept = capture ? this.capturing : this.listeners
    kept.set(type, (kept.get(type) ?? new Set()).add(listener))
  }
  removeEventListener(type: string, listener: Listener, capture?: boolean): void {
    ;(capture ? this.capturing : this.listeners).get(type)?.delete(listener)
  }
  /**
   * As a click or a key goes: to the capturing listeners from the top down to here, then to the others
   * here and on each parent. Answers the event.
   */
  dispatch(type: string, init: Record<string, unknown> = {}): FakeEvent {
    let stopped = false
    const event: FakeEvent = {
      ...init,
      type,
      target: this,
      defaultPrevented: false,
      preventDefault: () => void (event.defaultPrevented = true),
      stopPropagation: () => void (stopped = true)
    }
    const path: FakeElement[] = []
    for (let node: FakeElement | null = this; node; node = node.parent) path.push(node)
    for (const node of [...path].reverse()) {
      if (!stopped) for (const listener of node.capturing.get(type) ?? []) listener(event)
    }
    for (const node of path) {
      if (!stopped) for (const listener of node.listeners.get(type) ?? []) listener(event)
    }
    return event
  }
  click(): void {
    this.focus()
    this.dispatch('click')
  }
  focus(): void {
    this.ownerDocument.activeElement = this
  }
  blur(): void {
    if (this.ownerDocument.activeElement === this) this.ownerDocument.activeElement = this.ownerDocument.body
  }
  /** As a field's own: puts `text` in place of what is selected. */
  setRangeText(text: string, start: number, end: number): void {
    const value = this.value as string
    this.value = value.slice(0, start) + text + value.slice(end)
  }
  /** Nothing here has a place to be scrolled to. */
  scrollIntoView(): void {}
  getBoundingClientRect(): { left: number; top: number; width: number; height: number } {
    return { left: 0, top: 0, width: 0, height: 0 }
  }

  /** Every element under this one that passes. */
  all(test: (node: FakeElement) => boolean): FakeElement[] {
    return this.children.flatMap((child) => [...(test(child) ? [child] : []), ...child.all(test)])
  }
}

/** What a document or a window listens for, which a test fires by name. */
function heard() {
  const listeners = new Map<string, Set<(event: unknown) => void>>()
  return {
    addEventListener(type: string, listener: (event: unknown) => void, _options?: unknown): void {
      listeners.set(type, (listeners.get(type) ?? new Set()).add(listener))
    },
    removeEventListener(type: string, listener: (event: unknown) => void, _options?: unknown): void {
      listeners.get(type)?.delete(listener)
    },
    fire(type: string, event?: unknown): void {
      for (const listener of listeners.get(type) ?? []) listener(event)
    }
  }
}

export function fakeDocument() {
  const document = {
    activeElement: null as FakeElement | null,
    body: null as unknown as FakeElement,
    createElement: (tag: string): FakeElement => new FakeElement(tag, document),
    createElementNS: (_namespace: string, tag: string): FakeElement => document.createElement(tag),
    createTextNode(text: string): FakeElement {
      const node = new FakeElement('#text', document)
      node.textContent = text
      return node
    },
    ...heard(),
    visibilityState: 'visible' as 'visible' | 'hidden',
    hasFocus: () => true,
    defaultView: {
      ...heard(),
      setTimeout: (run: () => void, ms: number) => setTimeout(run, ms),
      clearTimeout: (timer: number) => clearTimeout(timer),
      /** Motion is wanted, unless a test says otherwise. */
      matchMedia: (_query: string) => ({ matches: false }),
      ResizeObserver: class {
        constructor(_resized: () => void) {}
        observe(_target: unknown) {}
        disconnect() {}
      },
      MutationObserver: class {
        constructor(_changed: () => void) {}
        observe(_target: unknown, _options: unknown) {}
        disconnect() {}
      }
    }
  }
  document.body = new FakeElement('body', document)
  return document
}

/** Makes `document` the fake for as long as a test needs it, and answers how to put it back. */
export function useFakeDocument(): { document: ReturnType<typeof fakeDocument>; restore(): void } {
  const before = Object.getOwnPropertyDescriptor(globalThis, 'document')
  const document = fakeDocument()
  Object.defineProperty(globalThis, 'document', { configurable: true, value: document })
  return {
    document,
    restore() {
      if (before) Object.defineProperty(globalThis, 'document', before)
      else Reflect.deleteProperty(globalThis, 'document')
    }
  }
}
