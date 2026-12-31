import { assert, test } from 'orca/testing'
import type { AgentAction } from '../../protocol.ts'
import { fakeClock } from '../../ui/testing/fake-clock.ts'
import type { Posts } from '../posts.ts'
import { createAgentSender, POST_GAP_MS } from './agent.ts'

const action = (seq: number, kind: AgentAction['kind'] = 'click'): AgentAction => ({
  seq, at: seq, kind, x: 0.5, y: 0.5
})
const move = (seq: number): AgentAction => action(seq, 'move')

function setup(allow = true) {
  const clock = fakeClock(1_000)
  const posted: { viewerId: string; actions: AgentAction[]; panel: string }[] = []
  let allowed = allow
  const posts = {
    agent(event: { viewerId: string; actions: AgentAction[] }, panel: string) {
      if (!allowed) return false
      posted.push({ ...event, panel })
      return true
    }
  } as unknown as Posts
  const sender = createAgentSender({ viewerId: 'v1', panel: 'panel', posts, clock })
  return { clock, posted, sender, allow: (value: boolean) => { allowed = value } }
}

test('the first list goes at once, then 500 ms later with moves joined and 16 kept', async () => {
  const { clock, posted, sender } = setup()
  sender.push([move(1)])
  assert.equal(posted.length, 1)
  assert.deepEqual(posted[0], { viewerId: 'v1', actions: [move(1)], panel: 'panel' })
  assert.equal(clock.pending(), 0)

  sender.push([move(2)])
  sender.push([move(3), action(4), move(5)])
  sender.push([move(6)])
  assert.equal(posted.length, 1)
  assert.equal(clock.pending(), 1)
  await clock.advance(POST_GAP_MS - 1)
  assert.equal(posted.length, 1)
  await clock.advance(1)
  assert.equal(posted.length, 2)
  assert.deepEqual(posted[1]!.actions, [move(3), action(4), move(6)])

  const many = setup()
  many.sender.push(Array.from({ length: 20 }, (_, i) => action(i + 1)))
  assert.equal(many.posted.length, 1)
  assert.deepEqual(many.posted[0]!.actions, Array.from({ length: 16 }, (_, i) => action(i + 5)))

  many.sender.push([move(1)])
  many.sender.push(Array.from({ length: 20 }, (_, i) => action(100 + i)))
  await many.clock.advance(POST_GAP_MS)
  assert.deepEqual(many.posted[1]!.actions, Array.from({ length: 16 }, (_, i) => action(104 + i)))
})

test('an empty list drops what waits, posts at once and is not posted twice', async () => {
  const { clock, posted, sender } = setup()
  sender.push([action(1)])
  sender.push([action(2)])
  await clock.advance(100)
  sender.push([])
  assert.equal(posted.length, 2)
  assert.deepEqual(posted[1], { viewerId: 'v1', actions: [], panel: 'panel' })
  assert.equal(clock.pending(), 0)
  sender.push([])
  assert.equal(posted.length, 2)

  sender.push([action(3)])
  assert.equal(posted.length, 2)
  await clock.advance(POST_GAP_MS - 1)
  assert.equal(posted.length, 2)
  await clock.advance(1)
  assert.equal(posted.length, 3)
  assert.deepEqual(posted[2]!.actions, [action(3)])

  sender.push([action(4)])
  sender.push([])
  assert.equal(posted.length, 4)
  assert.deepEqual(posted[3]!.actions, [])
})

test('a refused list is dropped and not kept for later', async () => {
  const { clock, posted, sender, allow } = setup(false)
  sender.push([action(1)])
  assert.equal(posted.length, 0)
  allow(true)
  await clock.advance(1_000)
  assert.equal(posted.length, 0)
  sender.push([action(2)])
  assert.deepEqual(posted.map((post) => post.actions), [[action(2)]])

  const timed = setup()
  timed.sender.push([action(1)])
  timed.allow(false)
  timed.sender.push([action(2)])
  await timed.clock.advance(POST_GAP_MS)
  assert.equal(timed.posted.length, 1)
  timed.allow(true)
  await timed.clock.advance(1_000)
  assert.equal(timed.posted.length, 1)
  timed.sender.push([action(3)])
  assert.deepEqual(timed.posted[1]!.actions, [action(3)])
})

test('stop ends the timer and nothing is posted after it', async () => {
  const { clock, posted, sender } = setup()
  sender.push([action(1)])
  sender.push([action(2)])
  assert.equal(clock.pending(), 1)
  sender.stop()
  assert.equal(clock.pending(), 0)
  await clock.advance(1_000)
  assert.equal(posted.length, 1)
  sender.push([action(3)])
  assert.equal(posted.length, 1)
})
