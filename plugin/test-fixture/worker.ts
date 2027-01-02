// Stands in for pasokon's worker: answers the contract from a named scenario and streams looping
// video, the recording to a panel and the generated clip to a tab. It never ships. It holds no
// capability and logs nothing.

import type { OrcaWorkerApi } from 'orca/worker'
import { registerActs } from './worker/acts.ts'
import { createPageKey } from './worker/page-key.ts'
import { createRequests, registerRest } from './worker/requests.ts'
import { registerSpaces } from './worker/spaces.ts'
import { createState, type Time } from './worker/state.ts'
import { createStreams } from './worker/stream.ts'
import { registerViewer } from './worker/viewer.ts'

const realTime: Time = {
  now: () => Date.now(),
  setTimer: (run, ms) => {
    const timer = setTimeout(run, ms)
    return () => clearTimeout(timer)
  }
}

let shutDown = () => {}

export default function activate(orca: OrcaWorkerApi, time: Time = realTime): void {
  const state = createState(orca, time)
  const streams = createStreams(orca, time, state)
  shutDown = streams.stop
  const requests = createRequests(orca, state, createPageKey(orca))
  registerRest(requests.answer, state, time)
  registerSpaces(requests.answer, state, streams, time)
  const viewers = registerViewer(requests.answer, state, streams, time)
  registerActs(orca, state, streams, viewers, requests)
}

export function deactivate(): void {
  shutDown()
}
