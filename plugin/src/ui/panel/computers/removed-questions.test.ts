import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Space } from '../../../protocol.ts'
import { fail, done } from '../../core/result.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, off, press, read, withClass } from '../../testing/fake-surface.ts'
import { snapshot, space } from '../../testing/snapshots.ts'
import { createRemovedQuestions } from './removed-questions.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const gone = space('old', { name: 'old-feature', removedWorkspace: 'old-feature' })

function setUp(spaces: Space[] = [gone, space('app')]) {
  const host = fakeSurface(fake.document, snapshot(1, { spaces }))
  const rows = new Map(
    ['old', 'app'].map((id) => {
      const row = fake.document.createElement('li')
      row.append(fake.document.createElement('button'))
      fake.document.body.append(row)
      return [id, row]
    })
  )
  const said: string[] = []
  const quiet = fake.document.createElement('h2')
  fake.document.body.append(quiet)
  const questions = createRemovedQuestions(host.surface, {
    rowOf: (id) => (rows.get(id) as unknown as HTMLElement) ?? null,
    say: (text) => void said.push(text),
    rest: () => quiet.focus()
  })
  questions.update()
  const row = rows.get('old')!
  return {
    ...host,
    said,
    quiet,
    row,
    button: (label: string) => buttons(row, label)[0]!,
    shown: () => read(row, 'pk-removed-text'),
    question() {
      const [box] = withClass(row, 'pk-confirm')
      if (!box) return null
      const [no, yes] = box.children[1]!.children
      return { text: box.children[0]!.textContent, no: no!, yes: yes! }
    },
    next(spaces: Space[]) {
      host.store.snapshot = snapshot(2, { spaces })
      questions.update()
    },
    lose() {
      host.store.lost = true
      questions.update()
    },
    other: rows.get('app')!
  }
}

test('the question is in the row of its computer, outside the row’s own button', () => {
  const r = setUp()
  assert.deepEqual(r.shown(), ['old-feature was removed. Keep its computer?'])
  assert.deepEqual(read(r.other, 'pk-removed-text'), [])
  assert.equal(r.row.children[0]!.contains(r.button('Keep')), false)
})

test('Keep sends once and holds both buttons until answered', async () => {
  const r = setUp()
  press(r.button('Keep'))
  press(r.button('Keep'))
  assert.deepEqual(r.calls, [['space.run', { spaceId: 'old', op: 'keep' }]])
  assert.deepEqual([off(r.button('Keep')), off(r.button('Delete…'))], [true, true])
  await r.answer(done(null))
  assert.equal(off(r.button('Keep')), false, 'until the Snapshot says it is answered')
  assert.equal(r.shown().length, 1)
})

test('Delete asks first, and only yes sends it', () => {
  const r = setUp()
  press(r.button('Delete…'))
  assert.equal(r.question()!.text, 'Delete old-feature? Its files are gone for good.')
  assert.equal(fake.document.activeElement, r.question()!.no)
  press(r.question()!.no)
  assert.deepEqual(r.calls, [])
  press(r.button('Delete…'))
  press(r.question()!.yes)
  assert.deepEqual(r.calls, [['space.run', { spaceId: 'old', op: 'delete' }]])
})

test('it is never answered for the person, and goes only when it is answered or the computer is gone', () => {
  const r = setUp()
  r.next([{ ...gone, status: { kind: 'stopped' } }])
  assert.equal(r.shown().length, 1)
  r.next([{ ...gone, removedWorkspace: null }])
  assert.deepEqual(r.shown(), [])
  r.next([gone])
  assert.equal(r.shown().length, 1)
  r.next([])
  assert.deepEqual(r.shown(), [])
  assert.deepEqual(r.calls, [])
})

test('a question about deleting is withdrawn when it cannot be done any more', () => {
  for (const after of [{ ...gone, removedWorkspace: null }, { ...gone, status: { kind: 'busy', op: 'stopping' } as const }]) {
    const r = setUp()
    press(r.button('Delete…'))
    r.next([after])
    assert.equal(r.question(), null)
    assert.deepEqual(r.calls, [])
  }
  const r = setUp()
  press(r.button('Delete…'))
  r.lose()
  assert.equal(r.question(), null)
})

test('a refusal shows under the question', async () => {
  const r = setUp()
  press(r.button('Keep'))
  await r.answer(fail('space_busy', 'It is busy.'))
  assert.deepEqual(read(r.row, 'pk-refused'), ['It is busy.'])
  assert.deepEqual(r.said, ['It is busy.'])
})

test('when the question goes while it has the focus, the page rests it, not on the row’s button', () => {
  const r = setUp()
  r.button('Keep').focus()
  r.next([{ ...gone, removedWorkspace: null }])
  assert.ok(fake.document.activeElement === r.quiet)
})

test('a press held while the question changes does nothing', () => {
  const r = setUp()
  const keep = r.button('Keep')
  keep.dispatch('pointerdown')
  r.next([{ ...gone, removedWorkspace: 'another' }])
  keep.dispatch('click', { detail: 1 })
  assert.deepEqual(r.calls, [])
})

test('the question about deleting goes with its computer’s row, and its yes then sends nothing', () => {
  const r = setUp()
  press(r.button('Delete…'))
  const { yes } = r.question()!
  r.next([space('app')])
  press(yes)
  assert.deepEqual([r.question(), r.calls], [null, []])
})

for (const [how, withdraw] of [
  ['while contact is lost', (r: ReturnType<typeof setUp>) => r.lose()],
  ['as its workspace is back', (r: ReturnType<typeof setUp>) => r.next([{ ...gone, removedWorkspace: null }])]
] as const) {
  test(`a question about deleting, withdrawn ${how}, leaves the focus where the page rests it`, () => {
    const r = setUp()
    press(r.button('Delete…'))
    withdraw(r)
    assert.equal(r.question(), null)
    assert.ok(fake.document.activeElement === r.quiet)
  })
}
