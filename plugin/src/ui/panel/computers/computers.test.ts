import { afterEach, assert, beforeEach, test } from 'orca/testing'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { withClass } from '../../testing/fake-surface.ts'
import { snapshot, space } from '../../testing/snapshots.ts'
import { computersModel } from './computers-model.ts'
import { createComputers } from './computers.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

function setUp() {
  const computers = createComputers(() => {})
  const element = computers.element as unknown as FakeElement
  fake.document.body.append(element)
  const update = (...ids: string[]) => computers.update(computersModel(snapshot(1, { spaces: ids.map((id) => space(id)) }), null))
  update('a', 'b')
  return { computers, element, update }
}

test('a row can be found, to put a question under it', () => {
  const { computers, element } = setUp()
  const row = computers.rowOf('b') as unknown as FakeElement
  assert.equal(element.contains(row), true)
  assert.equal(row.children[0]!.tagName, 'button')
  assert.equal(computers.rowOf('z'), null)
})

test('when the row that had the focus goes, the heading takes it', () => {
  const { computers, element, update } = setUp()
  const row = computers.rowOf('b') as unknown as FakeElement
  row.children[0]!.focus()
  update('a')
  assert.equal(fake.document.activeElement, withClass(element, 'pk-part-heading')[0])
  computers.focus()
  assert.equal(fake.document.activeElement?.textContent, 'Computers')
})
