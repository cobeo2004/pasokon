import { assert, test } from 'orca/testing'
import type { AgentAction, AgentActionKind } from '../../../protocol.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import { mayShow, stepOf } from './agent-model.ts'

const action = (kind: AgentActionKind, over: Partial<AgentAction> = {}): AgentAction => ({ seq: 1, at: 1000, kind, x: 0.25, y: 0.5, ...over })
const POINT = { x: 0.25, y: 0.5 }

/** Each kind, its ring count and the word it says. */
const KINDS: [AgentActionKind, number, AgentActionKind | null][] = [
  ['move', 0, null],
  ['click', 1, 'click'],
  ['double_click', 2, 'double_click'],
  ['right_click', 1, 'right_click'],
  ['drag', 0, 'drag'],
  ['scroll', 0, 'scroll'],
  ['type', 0, 'type'],
  ['key', 0, 'key']
]

for (const [kind, rings, word] of KINDS) {
  test(`${kind}: its place, ${rings} rings, no line, and its word`, () => {
    assert.deepEqual(stepOf(action(kind)), { point: POINT, rings, line: null, word })
  })
}

test('only a drag has a line, and only with both its ends', () => {
  const ends = { toX: 0.75, toY: 0.125 }
  assert.deepEqual(stepOf(action('drag', ends)), {
    point: POINT,
    rings: 0,
    line: { from: POINT, to: { x: 0.75, y: 0.125 } },
    word: 'drag'
  })
  for (const kind of KINDS.map(([name]) => name).filter((name) => name !== 'drag')) {
    assert.equal(stepOf(action(kind, ends))!.line, null, kind)
  }
})

test('a drag with no start has only its word', () => {
  const nothing = { point: null, rings: 0, line: null, word: 'drag' }
  assert.deepEqual(stepOf(action('drag', { x: null, y: null })), nothing)
  assert.deepEqual(stepOf(action('drag', { x: null, y: null, toX: 0.5, toY: 0.5 })), nothing)
})

test('a drag with a start and no end goes to the start, with no line', () => {
  for (const ends of [{}, { toX: 0.5 }, { toY: 0.5 }, { toX: NaN, toY: 0.5 }]) {
    assert.deepEqual(stepOf(action('drag', ends)), { point: POINT, rings: 0, line: null, word: 'drag' }, JSON.stringify(ends))
  }
})

test('a place with either half null or not a number counts as none', () => {
  const nowhere: [unknown, unknown][] = [[null, null], [null, 0.5], [0.5, null], [NaN, 0.5], [0.5, NaN], ['0.5', 0.5], [undefined, 0.5]]
  for (const [x, y] of nowhere) {
    assert.equal(stepOf(action('click', { x: x as number, y: y as number }))!.point, null, `${String(x)}, ${String(y)}`)
  }
})

test('a place outside the picture is limited to it, both ends of a drag too', () => {
  assert.deepEqual(stepOf(action('click', { x: -0.5, y: 1.5 }))!.point, { x: 0, y: 1 })
  assert.deepEqual(stepOf(action('click', { x: Infinity, y: -Infinity }))!.point, { x: 1, y: 0 })
  assert.deepEqual(stepOf(action('drag', { x: 2, y: -1, toX: -2, toY: 3 }))!.line, { from: { x: 1, y: 0 }, to: { x: 0, y: 1 } })
})

test('a kind this page does not know is skipped', () => {
  assert.equal(stepOf(action('pinch' as AgentActionKind)), null)
  assert.equal(stepOf(action('toString' as AgentActionKind)), null)
})

const SHOWN = {
  viewer: { kind: 'live', spaceId: 'app' },
  space: space('app'),
  health: 'ok',
  lost: false,
  busy: null
} as const

test('the pointer may show over a live picture of a running computer that an agent has', () => {
  assert.equal(mayShow(SHOWN), true)
  assert.equal(mayShow({ ...SHOWN, busy: 'handing' }), true, 'only a take hides it early')
})

/** Each thing that alone hides the pointer. */
const REASONS: Record<string, Partial<Parameters<typeof mayShow>[0]>> = {
  'a viewer that is closed': { viewer: { kind: 'closed' } },
  'a viewer still connecting': { viewer: { kind: 'connecting', spaceId: 'app', stalled: false } },
  'a viewer that ended': { viewer: { kind: 'ended', spaceId: 'app', why: 'displaced', message: '' } },
  'a viewer that failed': { viewer: { kind: 'failed', spaceId: 'app', message: null } },
  'contact lost': { lost: true },
  'health blocked': { health: 'blocked' },
  'health checking': { health: 'checking' },
  'no Snapshot yet': { health: null },
  'no computer': { space: null },
  'a paused computer': { space: space('app', { status: { kind: 'suspended', why: 'idle' } }) },
  'a stopped computer': { space: space('app', { status: { kind: 'stopped' } }) },
  'a busy computer': { space: space('app', { status: { kind: 'busy', op: 'stopping' } }) },
  'a failed computer': { space: space('app', { status: { kind: 'failed', message: 'x' } }) },
  'the person in control': { space: space('app', { lease: humanLease() }) },
  'an agent asking for the person': { space: space('app', { lease: askingLease() }) },
  'control being taken': { busy: 'taking' }
}

for (const [reason, over] of Object.entries(REASONS)) {
  test(`the pointer is not shown with ${reason}`, () => {
    assert.equal(mayShow({ ...SHOWN, space: space('app', { lease: agentLease() }), ...over }), false)
  })
}
