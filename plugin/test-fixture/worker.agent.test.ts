// `fixture.act` with `agent`: the worker telling the watching surface what the agent does.

import { afterEach, assert, test } from 'orca/testing'
import type { AgentAction } from '../src/protocol.ts'
import { start, stopWorker } from './worker/rig.ts'

afterEach(stopWorker)

const click = { kind: 'click', x: 0.5, y: 0.25 } as const
const drag = { kind: 'drag', x: 0.1, y: 0.2, toX: 0.8, toY: 0.9 } as const

async function watching() {
  const f = await start()
  const told = () =>
    f.w.posts
      .filter((p) => p.event === 'viewer.agent')
      .map((p) => ({ panel: p.panel, ...(p.payload as { viewerId: string; actions: AgentAction[] }) }))
  return { ...f, told }
}

test('the actions go to the watching surface alone, numbered and spaced', async () => {
  const f = await watching()
  const viewerId = await f.open()
  assert.ok((await f.w.request('fixture.act', { do: 'agent', actions: [click, drag], apartMs: 100 })).ok)
  assert.deepEqual(f.told(), [
    {
      panel: 'panel',
      viewerId,
      actions: [
        { ...click, seq: 1, at: 1_000_000 },
        { ...drag, seq: 2, at: 1_000_100 }
      ]
    }
  ])
})

test('seq goes on from post to post, and starts again with a new viewer', async () => {
  const f = await watching()
  await f.open()
  await f.w.request('fixture.act', { do: 'agent', actions: [click, click] })
  await f.w.request('fixture.act', { do: 'agent', actions: [] })
  await f.w.request('fixture.act', { do: 'agent', actions: [click] })
  await f.open()
  await f.w.request('fixture.act', { do: 'agent', actions: [click] })
  assert.deepEqual(f.told().map((post) => post.actions.map((action) => action.seq)), [[1, 2], [], [3], [1]])
  assert.deepEqual(f.told()[0]!.actions.map((action) => action.at), [1_000_000, 1_000_000])
})

test('with no viewer it answers as the other viewer acts do', async () => {
  const f = await watching()
  const answer = await f.w.request('fixture.act', { do: 'agent', actions: [click] })
  assert.deepEqual(answer, await f.w.request('fixture.act', { do: 'skip_seq' }))
  assert.equal(!answer.ok && answer.error.code, 'viewer_gone')
  assert.deepEqual(f.told(), [])
})

test('a worker that has stopped answering tells nothing', async () => {
  const f = await watching()
  await f.open()
  await f.w.request('fixture.act', { do: 'offline' })
  await f.w.request('fixture.act', { do: 'agent', actions: [click] })
  assert.deepEqual(f.told(), [])
  await f.w.request('fixture.act', { do: 'online' })
  await f.w.request('fixture.act', { do: 'agent', actions: [click] })
  assert.deepEqual(f.told().map((post) => post.actions.map((action) => action.seq)), [[1]])
})
