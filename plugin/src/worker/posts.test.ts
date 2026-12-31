import { assert, test } from 'orca/testing'
import type { OrcaWorkerApi } from 'orca/worker'
import type { AgentAction, Frame, Snapshot } from '../protocol.ts'
import { fakeClock } from '../ui/testing/fake-clock.ts'
import { createPosts } from './posts.ts'

const frame = (seq: number): Frame => ({
  viewerId: 'v1', epoch: 1, seq, codec: 'h264', key: true,
  width: 640, height: 400, timestampUs: seq, data: 'AA=='
})

function setup(start = 1_000) {
  const clock = fakeClock(start)
  const posted: { event: string; payload: unknown; panel?: string }[] = []
  const orca = {
    panels: {
      post: (event: string, payload: unknown, options?: { panel?: string }) =>
        posted.push({ event, payload, panel: options?.panel })
    }
  } as unknown as OrcaWorkerApi
  return { clock, posted, posts: createPosts({ orca, clock }) }
}

test('frames go while under 150 frames and 190 posts of all kinds, and the answer says whether they went', () => {
  const { posted, posts } = setup()
  for (let i = 0; i < 149; i++) assert.equal(posts.frame(frame(i + 1), 'panel'), true)
  assert.equal(posted.length, 149)
  assert.equal(posts.frame(frame(150), 'panel'), true)
  assert.equal(posts.frame(frame(151), 'panel'), false)
  assert.equal(posted.length, 150)

  const other = setup()
  for (let i = 0; i < 45; i++) other.posts.ended({ viewerId: `v${i}`, why: 'stream_failed', message: 'x' }, 'panel')
  for (let i = 0; i < 144; i++) assert.equal(other.posts.frame(frame(i + 1), 'panel'), true)
  assert.equal(other.posts.frame(frame(145), 'panel'), true, 'frames below 150, all posts reach 190')
  assert.equal(other.posts.frame(frame(146), 'panel'), false, '190 posts of all kinds blocks frames')
  assert.equal(other.posted.length, 45 + 145 + 0)
})

test('viewer.ended and state posts always go, and still count toward the all-posts budget', () => {
  const { posted, posts } = setup()
  for (let i = 0; i < 150; i++) posts.frame(frame(i + 1), 'panel')
  assert.equal(posts.frame(frame(151), 'panel'), false)
  const endedBefore = posted.length
  posts.ended({ viewerId: 'v1', why: 'timed_out', message: 'x' }, 'panel')
  assert.equal(posted.length, endedBefore + 1)
  assert.equal(posted.at(-1)?.panel, 'panel')
  const snapshot = { rev: 1 } as Snapshot
  posts.state(snapshot)
  assert.equal(posted.at(-1)?.event, 'state.changed')
  assert.equal(posted.at(-1)?.panel, undefined)
  assert.equal(posts.mayPostNow(), true)
})

test('the window is 10 s and drops old posts at its edge; mayPostNow allows 20 state posts', async () => {
  const { clock, posts } = setup(1_000)
  for (let i = 0; i < 150; i++) assert.equal(posts.frame(frame(i + 1), 'panel'), true)
  await clock.advance(9_999)
  assert.equal(posts.frame(frame(151), 'panel'), false)
  await clock.advance(1)
  assert.equal(posts.frame(frame(151), 'panel'), true)

  const second = setup(10_000)
  for (let i = 0; i < 19; i++) {
    second.posts.state({ rev: i } as Snapshot)
    assert.equal(second.posts.mayPostNow(), true, `${i + 1} state posts`)
  }
  second.posts.state({ rev: 19 } as Snapshot)
  assert.equal(second.posts.mayPostNow(), false, '20 state posts in the window')
  second.posts.ended({ viewerId: 'v1', why: 'timed_out', message: 'x' }, 'panel')
  assert.equal(second.posts.mayPostNow(), false, 'viewer.ended is not a state post')
  await second.clock.advance(9_999)
  assert.equal(second.posts.mayPostNow(), false)
  await second.clock.advance(1)
  assert.equal(second.posts.mayPostNow(), true)
})

const agentAction = (seq: number): AgentAction => ({
  seq, at: seq, kind: 'click', x: 0.5, y: 0.5
})
const agentList = (seq = 1) => ({ viewerId: 'v1', actions: [agentAction(seq)] })

test('agent lists have a limit of 20 and count toward the 190 with frames', () => {
  const own = setup()
  for (let i = 0; i < 20; i++) {
    assert.equal(own.posts.agent(agentList(i + 1), 'panel'), true, `${i + 1}`)
  }
  assert.equal(own.posts.agent(agentList(21), 'panel'), false, 'the 21st action list is left out')
  assert.equal(own.posts.agent({ viewerId: 'v1', actions: [] }, 'panel'), true, 'an empty list only needs the 190')
  assert.equal(own.posts.state({ rev: 1 } as Snapshot), undefined)
  assert.equal(own.posted.at(-1)?.event, 'state.changed')
  assert.equal(own.posts.mayPostNow(), true, 'agent posts are not state posts')

  const exact = setup()
  for (let i = 0; i < 150; i++) assert.equal(exact.posts.frame(frame(i + 1), 'panel'), true)
  for (let i = 0; i < 20; i++) exact.posts.state({ rev: i } as Snapshot)
  for (let i = 0; i < 20; i++) {
    assert.equal(exact.posts.agent(agentList(i + 1), 'panel'), true, `agent ${i + 1}`)
  }
  assert.equal(exact.posted.length, 190)
  assert.equal(exact.posts.frame(frame(151), 'panel'), false)
  exact.posts.state({ rev: 99 } as Snapshot)
  assert.equal(exact.posted.at(-1)?.event, 'state.changed', 'state still goes')
  exact.posts.ended({ viewerId: 'v1', why: 'timed_out', message: 'x' }, 'panel')
  assert.equal(exact.posted.at(-1)?.event, 'viewer.ended', 'viewer.ended still goes')

  const almost = setup()
  for (let i = 0; i < 150; i++) almost.posts.frame(frame(i + 1), 'panel')
  for (let i = 0; i < 20; i++) almost.posts.state({ rev: i } as Snapshot)
  for (let i = 0; i < 19; i++) assert.equal(almost.posts.agent(agentList(i + 1), 'panel'), true)
  assert.equal(almost.posts.agent({ viewerId: 'v1', actions: [] }, 'panel'), true)
  assert.equal(almost.posts.agent({ viewerId: 'v1', actions: [] }, 'panel'), false, '190 all posts')
})
