import { assert, mountWorker, type TestWorker } from 'orca/testing'
import type { PanelRequestContext } from 'orca/worker'
import { PAGE_KEY_SECRET, type Frame } from '../../src/protocol.ts'
import { fakeClock } from '../../src/ui/testing/fake-clock.ts'
import type { KeylessWorker } from '../../src/ui/testing/keyless-worker.ts'
import activate, { deactivate } from '../worker.ts'
import { isGuarded } from './page-key.ts'

let worker: TestWorker | undefined

/** For `afterEach`: stops the worker `start` mounted last. */
export const stopWorker = () => worker?.deactivate()

export type Orca = Parameters<typeof activate>[0]
/**
 * Orca gives each open panel its own id. The test host gives every caller `test-panel` and takes
 * the caller's name as its contribution, so use that as the id.
 */
export function withPanelIds(orca: Orca): Orca {
  const handle = (name: string, run: (input: unknown, context: PanelRequestContext) => unknown) =>
    orca.panels.handle(name as 'x', (input, context) =>
      run(input, { ...context, panel: { ...context.panel, id: context.panel.contributionId } })
    )
  return { ...orca, panels: { post: orca.panels.post, handle: handle as Orca['panels']['handle'] } }
}

/** As a page does, what a test asks by hand goes with the key the stand-in wrote last. */
export function withPageKey(orca: Orca): Orca {
  let key: unknown
  const handle = (name: string, run: (input: unknown, context: PanelRequestContext) => unknown) =>
    orca.panels.handle(name as 'x', (input, context) =>
      run(isGuarded(name) ? { ...(input as object), pageKey: key } : input, context)
    )
  const secrets: Orca['secrets'] = {
    get: (name) => orca.secrets.get(name),
    set: (name, value) => {
      if (name === PAGE_KEY_SECRET) key = value
      return orca.secrets.set(name, value)
    },
    delete: (name) => orca.secrets.delete(name)
  }
  return { ...orca, secrets, panels: { post: orca.panels.post, handle: handle as Orca['panels']['handle'] } }
}

/** `keyed: false` asks as a shell would: nothing is added to what a test writes. */
export async function start({ keyed = true } = {}) {
  const clock = fakeClock(1_000_000)
  worker = await mountWorker({
    default: (orca) => activate(keyed ? withPageKey(withPanelIds(orca)) : withPanelIds(orca), clock),
    deactivate
  })
  const w = worker as KeylessWorker
  const frames = () => w.posts.filter((p) => p.event === 'viewer.frame').map((p) => p.payload as Frame)
  const ended = () => w.posts.filter((p) => p.event === 'viewer.ended').map((p) => p.payload as { viewerId: string; why: string })
  const state = () => w.request('state.get')
  async function open(codecs: ('h264' | 'jpeg')[] = ['h264', 'jpeg'], profile: 'panel' | 'tab' = 'panel') {
    const answer = await w.request('viewer.open', { spaceId: 'app', profile, codecs, takeOver: true })
    assert.ok(answer.ok)
    return answer.value.viewerId
  }
  /** Time passes with a surface heartbeating, as a real one does. */
  async function watch(viewerId: string, ms: number) {
    for (let t = 0; t < ms; t += 1000) {
      await clock.advance(Math.min(1000, ms - t))
      await w.request('viewer.heartbeat', { viewerId, lastSeq: 0, needKey: false })
    }
  }
  return { w, clock, frames, ended, state, open, watch }
}
