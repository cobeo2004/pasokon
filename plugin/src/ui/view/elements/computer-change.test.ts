// When the computer on show changes, a focus on the old one's part goes where the page says.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { settle } from '../../testing/fake-clock.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { moveFocusOnChange } from './computer-change.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

/** A page with a part, its name and words where a key does nothing, and something outside it. */
function setUp() {
  const [part, button, name, words, outside] = ['div', 'button', 'h2', 'p', 'button'].map((tag) =>
    fake.document.createElement(tag)
  ) as [FakeElement, FakeElement, FakeElement, FakeElement, FakeElement]
  part.append(button, name, words)
  fake.document.body.append(part, outside)
  const listeners: (() => void)[] = []
  const surface = {
    document: fake.document as unknown as Document,
    space: null as { id: string } | null,
    onChange: (run: () => void) => void listeners.push(run)
  }
  let moves = 0
  moveFocusOnChange(surface, {
    parts: () => [part as unknown as Element],
    stays: () => [name, words] as unknown as HTMLElement[],
    move: () => (moves++, name.focus())
  })
  /** The computer on show becomes `id`, and then the page draws, as `redraw` does. */
  async function show(id: string | null, redraw = () => {}) {
    surface.space = id === null ? null : { id }
    for (const run of listeners) run()
    redraw()
    await settle()
  }
  return { button, name, words, outside, show, moves: () => moves }
}

const focus = () => fake.document.activeElement

test('a focus on a control of the old computer goes to the new one’s name', async () => {
  for (const next of ['docs', null]) {
    const page = setUp()
    await page.show('app')
    page.button.focus()
    await page.show(next)
    assert.ok(focus() === page.name, String(next))
  }
})

test('it is noted before the page draws, which may take the focus off what goes', async () => {
  const page = setUp()
  await page.show('app')
  page.button.focus()
  await page.show('docs', () => page.button.blur())
  assert.ok(focus() === page.name)
})

test('a control of the part that is given the focus as the page draws loses it again', async () => {
  const page = setUp()
  await page.show('app')
  page.outside.focus()
  await page.show('docs', () => page.button.focus())
  assert.ok(focus() === page.name)
})

test('where a key does nothing, the focus may stay', async () => {
  const page = setUp()
  await page.show('app')
  for (const at of [page.words, page.name]) {
    page.button.focus()
    await page.show(at === page.words ? 'docs' : 'web', () => at.focus())
    assert.ok(focus() === at)
  }
  assert.equal(page.moves(), 0)
})

test('but not once that place is hidden, itself or what is around it', async () => {
  for (const hide of ['words', 'around'] as const) {
    const page = setUp()
    await page.show('app')
    page.words.focus()
    await page.show('docs', () => {
      if (hide === 'words') page.words.hidden = true
      else page.words.parentElement!.hidden = true
    })
    assert.equal(page.moves(), 1, hide)
  }
})

test('nothing moves from outside the part, or while the computer stays the same', async () => {
  const page = setUp()
  await page.show('app')
  page.button.focus()
  await page.show('app')
  assert.ok(focus() === page.button)
  page.outside.focus()
  await page.show('docs')
  assert.ok(focus() === page.outside)
  assert.equal(page.moves(), 0)
})
