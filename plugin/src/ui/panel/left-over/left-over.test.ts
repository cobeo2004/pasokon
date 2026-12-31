import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Orphan } from '../../../protocol.ts'
import { done, fail } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, off, press, read, seen, withClass } from '../../testing/fake-surface.ts'
import { snapshot } from '../../testing/snapshots.ts'
import { createLeftOver } from './left-over.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const old: Orphan = { runtimeId: 'r1', backend: 'docker', label: 'pasokon-old', createdAt: null, running: true, workspaceName: null }
const scratch: Orphan = { ...old, runtimeId: 'r2', label: 'pasokon-scratch', running: false }

function setUp(orphans = [old, scratch]) {
  const host = fakeSurface(fake.document, snapshot(1, { orphans }))
  const attached: string[] = []
  const said: string[] = []
  let gone = 0
  const made = createLeftOver(host.surface, {
    onAttach: () => (id) => void attached.push(id),
    onGone: () => void gone++,
    say: (text) => void said.push(text)
  })
  const element = made.element as unknown as FakeElement
  fake.document.body.append(element)
  made.update()
  const row = (label: string) => withClass(element, 'pk-orphan').find((node) => node.textContent!.includes(label))!
  return {
    ...host,
    element,
    attached,
    said,
    gone: () => gone,
    row,
    button: (label: string, orphanLabel = 'pasokon-old') => buttons(row(orphanLabel), label)[0]!,
    question() {
      const [box] = withClass(element, 'pk-confirm')
      if (!box) return null
      const [no, yes] = box.children[1]!.children
      return { text: box.children[0]!.textContent, no: no!, yes: yes! }
    },
    next(orphans: Orphan[]) {
      host.store.snapshot = snapshot(2, { orphans })
      made.update()
    },
    lose() {
      host.store.lost = true
      made.update()
    }
  }
}

test('it lists what is left over, and is hidden when there is nothing', () => {
  const r = setUp()
  assert.equal(seen(r.element), true)
  assert.deepEqual(read(r.element, 'pk-orphan-label'), ['pasokon-old', 'pasokon-scratch'])
  assert.equal(r.element.textContent!.includes("These were started by pasokon but aren't linked to anything."), true)
  assert.equal(buttons(r.row('pasokon-scratch'), 'Stop').length, 0)
  r.next([])
  assert.equal(seen(r.element), false)
})

test('Re-attach sends once, holds the row, and hands on the new computer', async () => {
  const r = setUp()
  press(r.button('Re-attach'))
  press(r.button('Re-attach'))
  assert.deepEqual(r.calls, [['orphan.run', { runtimeId: 'r1', op: 'reattach' }]])
  assert.deepEqual(['Re-attach', 'Stop', 'Delete…'].map((label) => off(r.button(label))), [true, true, true])
  assert.equal(off(r.button('Delete…', 'pasokon-scratch')), false)
  await r.answer(done({ spaceId: 's1' }))
  assert.deepEqual(r.attached, ['s1'])
})

test('a refusal shows under its row', async () => {
  const r = setUp()
  press(r.button('Re-attach'))
  await r.answer(fail('backend_failed', 'It did not answer.'))
  assert.deepEqual(read(r.row('pasokon-old'), 'pk-refused'), ['It did not answer.'])
  assert.deepEqual(read(r.row('pasokon-scratch'), 'pk-refused'), [])
  assert.deepEqual(r.said, ['It did not answer.'])
  press(r.button('Re-attach'))
  assert.deepEqual(read(r.row('pasokon-old'), 'pk-refused'), [])
})

test('Stop and Delete ask first, and only yes sends them', () => {
  for (const [label, op, question] of [
    ['Stop', 'stop', 'Stop pasokon-old? Its files are kept, but open apps close and unsaved work is lost.'],
    ['Delete…', 'delete', 'Delete this leftover computer? Its files are gone for good.']
  ] as const) {
    const r = setUp()
    press(r.button(label))
    assert.equal(r.question()!.text, question)
    assert.equal(fake.document.activeElement, r.question()!.no)
    press(r.question()!.no)
    assert.deepEqual(r.calls, [])
    press(r.button(label))
    press(r.question()!.yes)
    assert.deepEqual(r.calls, [['orphan.run', { runtimeId: 'r1', op }]])
  }
})

test('one question at a time, under its row', () => {
  const r = setUp()
  press(r.button('Delete…'))
  press(r.button('Delete…', 'pasokon-scratch'))
  assert.equal(withClass(r.element, 'pk-confirm').length, 1)
  assert.equal(r.row('pasokon-scratch').contains(withClass(r.element, 'pk-confirm')[0]!), true)
})

test('a question is withdrawn when what it asks about goes or cannot be done, and without contact', () => {
  const gone = setUp()
  press(gone.button('Delete…'))
  gone.next([scratch])
  assert.equal(gone.question(), null)
  const stopped = setUp()
  press(stopped.button('Stop'))
  stopped.next([{ ...old, running: false }, scratch])
  assert.equal(stopped.question(), null)
  const lost = setUp()
  press(lost.button('Delete…'))
  lost.lose()
  assert.equal(lost.question(), null)
  for (const r of [gone, stopped, lost]) assert.deepEqual(r.calls, [])
})

test('a press held while its row changes does nothing', () => {
  for (const label of ['Re-attach', 'Delete…']) {
    const r = setUp()
    const button = r.button(label)
    button.dispatch('pointerdown')
    r.next([{ ...old, running: false }, scratch])
    button.dispatch('click', { detail: 1 })
    assert.deepEqual([r.calls.length, r.question()], [0, null], label)
  }
})

test('rows are kept by runtime id, with the focus', () => {
  const r = setUp()
  const button = r.button('Delete…', 'pasokon-scratch')
  button.focus()
  r.next([scratch, old])
  assert.equal(r.button('Delete…', 'pasokon-scratch'), button)
  assert.equal(fake.document.activeElement, button)
  r.next([old])
  assert.equal(fake.document.activeElement, withClass(r.element, 'pk-part-heading')[0])
})

test('without contact every button is off and does nothing', () => {
  const r = setUp()
  r.lose()
  for (const button of r.element.all((node) => node.tagName === 'button' && seen(node))) {
    assert.equal(off(button), true, button.textContent!)
    press(button)
  }
  assert.deepEqual([r.calls.length, r.question()], [0, null])
})

test('a question that has been withdrawn sends nothing, whatever is pressed', () => {
  const gone = setUp()
  press(gone.button('Delete…'))
  const first = gone.question()!.yes
  gone.next([scratch])
  press(first)
  const lost = setUp()
  press(lost.button('Delete…'))
  const second = lost.question()!.yes
  lost.lose()
  press(second)
  assert.deepEqual([gone.calls, lost.calls], [[], []])
})

test('Re-attach withdraws the question about deleting the same one', () => {
  const r = setUp()
  press(r.button('Delete…'))
  const { yes } = r.question()!
  press(r.button('Re-attach'))
  assert.equal(r.question(), null)
  press(yes)
  assert.deepEqual(r.calls, [['orphan.run', { runtimeId: 'r1', op: 'reattach' }]])
})

test('a withdrawn question leaves the focus on the part’s heading', () => {
  const r = setUp()
  press(r.button('Delete…'))
  r.lose()
  assert.ok(fake.document.activeElement === r.element.all((node) => node.className === 'pk-part-heading')[0])
})

test('it tells who listens when the last one goes while it has the focus, and not otherwise', () => {
  const focused = setUp([old])
  focused.button('Delete…').focus()
  focused.next([])
  focused.next([])
  assert.equal(focused.gone(), 1)
  const elsewhere = setUp([old])
  const other = fake.document.createElement('button')
  fake.document.body.append(other)
  other.focus()
  elsewhere.next([])
  assert.equal(elsewhere.gone(), 0)
})
