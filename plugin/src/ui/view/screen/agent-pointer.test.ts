// The layer the agent's actions are drawn on: what each action draws, for how long, and what takes it
// away.

import { afterEach, assert, beforeEach, test } from 'orca/testing'
import type { AgentAction, AgentActionKind } from '../../../protocol.ts'
import { agentPointerRig } from '../../testing/agent-pointer-rig.ts'
import { useFakeDocument } from '../../testing/fake-dom.ts'
import { space } from '../../testing/snapshots.ts'

let fake: ReturnType<typeof useFakeDocument>
beforeEach(() => void (fake = useFakeDocument()))
afterEach(() => fake.restore())

const action = (kind: AgentActionKind, over: Partial<AgentAction> = {}): AgentAction => ({ seq: 1, at: 1000, kind, x: 0.25, y: 0.5, ...over })
const NOWHERE = { x: null, y: null }

const setUp = (options?: { still: boolean }) => agentPointerRig(fake.document, options)

test('before an action it shows nothing, and it is for the eye alone', () => {
  const s = setUp()
  assert.equal(s.shown(), false)
  assert.equal(s.layer.getAttribute('aria-hidden'), 'true')
  s.post(action('click'))
  for (const node of [s.layer, ...s.layer.all(() => true)]) {
    for (const name of ['tabindex', 'title', 'role', 'aria-live']) assert.equal(node.getAttribute(name), null, name)
    assert.ok(node.title === undefined && node.tabIndex === undefined)
    assert.ok(!['button', 'a', 'input', 'select', 'textarea'].includes(node.tagName))
  }
})

test('the layer is exactly the drawn picture, and the pointer is placed in percent of it', () => {
  const s = setUp()
  s.post(action('click'))
  assert.equal(s.shown(), true)
  const { left, top, width, height } = s.layer.style
  assert.deepEqual([left, top, width, height], ['0px', '75px', '400px', '250px'])
  assert.deepEqual(s.tip(), ['25%', '50%'])
  assert.equal(s.word(), 'Click')
  // 16 right of and 18 below (100, 125), in pixels of the picture.
  assert.deepEqual(s.pill(), ['116px', '143px'])
})

test('a resize moves the layer and places the word again', () => {
  const s = setUp()
  assert.equal(s.watched(), 2, 'its size, and its shape')
  s.post(action('click'))
  s.resize({ width: 800 })
  const { left, top, width, height } = s.layer.style
  assert.deepEqual([left, top, width, height], ['80px', '0px', '640px', '400px'])
  assert.deepEqual(s.tip(), ['25%', '50%'])
  assert.deepEqual(s.pill(), ['176px', '218px'])
})

test('a new shape of picture in the same box moves the layer onto it and places the word again', () => {
  const s = setUp()
  assert.deepEqual(s.asked(), { attributes: true, attributeFilter: ['width', 'height'] })
  s.post(action('click'))
  s.reshape({ width: 400 }) // a square now: 400 by 400, filling the box
  const { left, top, width, height } = s.layer.style
  assert.deepEqual([left, top, width, height], ['0px', '0px', '400px', '400px'])
  assert.deepEqual(s.pill(), ['116px', '218px'])
})

test('a resize or a new shape takes the pointer to its end at once, and the next action moves as ever', () => {
  const s = setUp()
  const drag = action('drag', { toX: 0.75, toY: 0.25 })
  for (const change of [() => s.resize({ width: 800 }), () => s.reshape({ width: 400 })]) {
    s.post(drag)
    assert.equal(s.gait(), 'pk-agent-pointer pk-agent-pointer--drag')
    change()
    assert.equal(s.gait(), 'pk-agent-pointer pk-agent-pointer--jump')
    assert.deepEqual(s.tip(), ['75%', '25%'])
  }
  s.post(action('click'))
  assert.equal(s.gait(), 'pk-agent-pointer')
})

test('a hidden page takes it away at once, timers and all, and nothing comes back by itself', () => {
  const s = setUp()
  s.post(action('double_click'), action('drag', { seq: 2, at: 1100, toX: 1, toY: 1 }))
  s.hide()
  assert.deepEqual([s.shown(), s.rings().length, s.lines().length, s.clock.pending()], [false, 0, 0, 0])
  s.hide(false)
  s.change()
  assert.equal(s.shown(), false)
  s.post(action('click'))
  assert.equal(s.shown(), true)
})

test('a visibility change that leaves it showing leaves it', () => {
  const s = setUp()
  s.post(action('click'))
  s.hide(false)
  assert.equal(s.shown(), true)
})

test('a click has one ring for 450 ms, a double click two, 120 ms apart', async () => {
  const s = setUp()
  s.post(action('right_click'))
  assert.equal(s.word(), 'Right-click')
  assert.deepEqual(s.rings().map((ring) => [ring.style.left, ring.style.top]), [['25%', '50%']])
  await s.clock.advance(450)
  assert.equal(s.rings().length, 0)

  s.post(action('double_click'))
  assert.equal(s.word(), 'Double-click')
  assert.equal(s.named('pk-agent-ring--again').length, 1)
  assert.equal(s.rings().length, 2)
  await s.clock.advance(450)
  assert.equal(s.rings().length, 1)
  await s.clock.advance(120)
  assert.equal(s.rings().length, 0)
})

test('each other kind says its word with no ring, and a move says none', () => {
  const s = setUp()
  for (const [kind, word] of [['scroll', 'Scroll'], ['type', 'Typing'], ['key', 'Key'], ['move', '']] as const) {
    s.post(action(kind))
    assert.deepEqual([s.word(), s.rings().length, s.tip()], [word, 0, ['25%', '50%']], kind)
  }
})

test('a drag ends with the pointer at its end and a line to it, which goes after 1 s', async () => {
  const s = setUp()
  s.post(action('drag', { toX: 0.75, toY: 0.25 }))
  assert.deepEqual(s.tip(), ['75%', '25%'])
  assert.equal(s.word(), 'Drag')
  const [line] = s.lines()
  assert.deepEqual(
    ['x1', 'y1', 'x2', 'y2', 'pathLength'].map((name) => line!.getAttribute(name)),
    ['25%', '50%', '75%', '25%', '1']
  )
  // The word is beside where the pointer ends: (300, 62.5).
  assert.deepEqual(s.pill(), ['316px', '80.5px'])
  await s.clock.advance(999)
  assert.equal(s.lines().length, 1)
  await s.clock.advance(1)
  assert.equal(s.lines().length, 0)
})

test('with motion reduced the line shows for 600 ms and the rings stand for 450', async () => {
  const s = setUp({ still: true })
  s.post(action('drag', { toX: 0.75, toY: 0.25 }))
  await s.clock.advance(599)
  assert.equal(s.lines().length, 1)
  await s.clock.advance(1)
  assert.equal(s.lines().length, 0)
  s.post(action('double_click'))
  await s.clock.advance(450)
  assert.equal(s.rings().length, 0)
})

test('a drag with no end goes to the start, and one with no start says only its word', () => {
  const s = setUp()
  s.post(action('drag'))
  assert.deepEqual([s.tip(), s.lines().length, s.word()], [['25%', '50%'], 0, 'Drag'])
  s.post(action('drag', NOWHERE))
  assert.deepEqual([s.tip(), s.lines().length, s.word()], [null, 0, 'Drag'])
})

test('with no place there is no pointer and no ring, only the word in the lower left', () => {
  const s = setUp()
  s.post(action('click'))
  s.post(action('type', NOWHERE))
  assert.deepEqual([s.tip(), s.rings().length, s.word()], [null, 0, 'Typing'])
  // 8 from the left and from the bottom; the fake word has no size.
  assert.deepEqual(s.pill(), ['8px', '242px'])
})

test('3 s after the last action it fades for 400 ms and is hidden; an action meanwhile brings it back', async () => {
  const s = setUp()
  s.post(action('click'))
  await s.clock.advance(2999)
  assert.equal(s.leaving(), false)
  await s.clock.advance(1)
  assert.deepEqual([s.leaving(), s.shown()], [true, true])
  await s.clock.advance(200)
  s.post(action('type'))
  assert.deepEqual([s.leaving(), s.shown()], [false, true])
  await s.clock.advance(3399)
  assert.deepEqual([s.leaving(), s.shown()], [true, true])
  await s.clock.advance(1)
  assert.equal(s.shown(), false)
  assert.equal(s.clock.pending(), 0)
})

test('an empty list takes it away at once, timers and all', () => {
  const s = setUp()
  s.post(action('double_click'))
  s.post()
  assert.deepEqual([s.shown(), s.rings().length, s.clock.pending()], [false, 0, 0])
})

/** Each change that takes it away. */
const CHANGES: Record<string, (s: ReturnType<typeof setUp>) => void> = {
  'control being taken': (s) => (s.surface.busy = 'taking'),
  'the viewer connecting again': (s) => (s.surface.viewer = { kind: 'connecting', spaceId: 'app' }),
  'another computer': (s) => (s.surface.space = space('web'))
}

for (const [change, make] of Object.entries(CHANGES)) {
  test(`${change} takes it away at once, and nothing comes back with the next change`, () => {
    const s = setUp()
    s.post(action('double_click'), action('drag', { seq: 2, at: 1100, toX: 1, toY: 1 }))
    make(s)
    s.change()
    assert.deepEqual([s.shown(), s.rings().length, s.lines().length, s.clock.pending()], [false, 0, 0, 0])
    s.surface.busy = null
    s.surface.viewer = { kind: 'live', spaceId: 'app' }
    s.change()
    assert.equal(s.shown(), false)
  })
}

test('a change that leaves it allowed leaves it', () => {
  const s = setUp()
  s.post(action('click'))
  s.change()
  assert.equal(s.shown(), true)
})

test('nothing is drawn for actions that come while it may not show', () => {
  const s = setUp()
  s.surface.busy = 'taking'
  s.post(action('click'))
  assert.deepEqual([s.shown(), s.clock.pending()], [false, 0])
})

test('dispose takes it away, stops its timers and stops listening', () => {
  const s = setUp()
  s.post(action('double_click'), action('drag', { seq: 2, at: 1100, toX: 1, toY: 1 }))
  assert.equal(s.listeningForHidden(), 1)
  s.pointer.dispose()
  assert.deepEqual([s.shown(), s.clock.pending(), s.listening(), s.watched(), s.listeningForHidden()], [false, 0, false, 0, 0])
})
