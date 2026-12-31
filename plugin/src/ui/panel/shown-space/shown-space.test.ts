// The shown computer's part, as it stops showing all of that computer.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { Surface } from '../../view/surface/surface.ts'
import { useFakeDocument, type FakeElement } from '../../testing/fake-dom.ts'
import { buttons, fakeSurface, press } from '../../testing/fake-surface.ts'
import { humanLease, snapshot, space } from '../../testing/snapshots.ts'
import { createShownSpace } from './shown-space.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

test('More’s question goes before the focus is taken off what hides, so it can still be placed', () => {
  Object.assign(fake.document.defaultView, { addEventListener() {}, removeEventListener() {} })
  const app = space('app', { lease: humanLease(2) })
  const host = fakeSurface(fake.document, snapshot(1, { spaces: [app] }))
  const canvas = fake.document.createElement('canvas')
  const surface = Object.assign(host.surface as object, {
    kind: 'panel',
    canvas,
    space: app,
    viewer: { kind: 'closed' },
    busy: null,
    onChange: () => () => {},
    onAgent: () => () => {}
  }) as unknown as Surface
  const shown = createShownSpace(surface, {
    under: fake.document.createElement('div') as unknown as HTMLElement,
    onRefused: () => false,
    onLogs() {}
  })
  const element = shown.element as unknown as FakeElement
  fake.document.body.append(element)
  shown.update({ kind: 'space', name: 'app', meta: 'Docker · Running' }, app)
  press(buttons(element, 'More')[0]!)
  press(buttons(element, 'Reset…')[0]!)
  assert.equal(fake.document.activeElement!.textContent, 'Cancel')
  // Only the name and the lease strip stay, as under Setup while the person holds the computer.
  shown.update({ kind: 'setup', holding: 'app' }, app)
  assert.equal(buttons(element, 'Cancel').length, 0)
  assert.equal(fake.document.activeElement!.textContent, 'app')
})
