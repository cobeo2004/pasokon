import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { el, setText } from './el.ts'

// Just enough of a document to see what `el` does to an element.
type Fake = {
  tag: string
  className: string
  attributes: Record<string, string>
  listeners: Record<string, unknown>
  children: unknown[]
  [property: string]: unknown
}

const before = Object.getOwnPropertyDescriptor(globalThis, 'document')

beforeEach(() => {
  const createElement = (tag: string): Fake => ({
    tag,
    className: '',
    attributes: {},
    listeners: {},
    children: [],
    setAttribute(this: Fake, name: string, value: string) {
      this.attributes[name] = value
    },
    addEventListener(this: Fake, name: string, run: unknown) {
      this.listeners[name] = run
    },
    append(this: Fake, child: unknown) {
      this.children.push(child)
    }
  })
  Object.defineProperty(globalThis, 'document', { configurable: true, value: { createElement } })
})

afterEach(() => {
  if (before) Object.defineProperty(globalThis, 'document', before)
  else Reflect.deleteProperty(globalThis, 'document')
})

const made = (node: unknown) => node as Fake

test('text children are appended as text, and empty ones are left out', () => {
  const inner = el('b', null, 'bold')
  const node = made(el('p', null, '<img src=x onerror=alert(1)>', inner, false, null, undefined, ''))
  assert.deepEqual(node.children, ['<img src=x onerror=alert(1)>', inner, ''])
})

test('class, listeners, attributes and properties each go where they belong', () => {
  const press = () => {}
  const node = made(
    el('button', { class: 'btn', onclick: press, 'aria-label': 'Close', role: 'menuitem', type: 'button', tabIndex: 0 })
  )
  assert.equal(node.className, 'btn')
  assert.equal(node.listeners.click, press)
  assert.deepEqual(node.attributes, { 'aria-label': 'Close', role: 'menuitem' })
  assert.equal(node.type, 'button')
  assert.equal(node.tabIndex, 0)
})

test('a prop that is off is not set', () => {
  const node = made(el('button', { disabled: false, hidden: undefined, title: null }))
  assert.ok(!('disabled' in node) && !('hidden' in node) && !('title' in node))
})

test('markup can never be set', () => {
  assert.throws(() => el('p', { innerHTML: '<b>x</b>' }))
  assert.throws(() => el('p', { outerHTML: '<b>x</b>' }))
})

test('setText writes only when the text changes', () => {
  let writes = 0
  let value = ''
  const node = {
    get textContent() {
      return value
    },
    set textContent(next: string) {
      writes++
      value = next
    }
  }
  setText(node, 'a')
  setText(node, 'a')
  setText(node, 'b')
  assert.equal(writes, 2)
})
