// What both fixture pages do: the shared UI core and the player on the fixture worker's video, with
// the state in plain words. Slices 2 and 3 put the real panel and full tab in their place.

import type { Snapshot } from '../src/protocol.ts'
import { createStore, type Request } from '../src/ui/core/store.ts'
import { createViewerClient } from '../src/ui/core/viewer-client.ts'
import { createPlayer } from '../src/ui/view/player.ts'

/** The Space a page shows, or why it shows none. */
export type Choice = { spaceId: string } | { spaceId: null; why: string }

const LOST = 'Lost contact with pasokon. Trying again…'

/** Starts the page. Call what it returns when `choose` would now answer differently. */
export function startPage(surface: 'panel' | 'tab', choose: (snapshot: Snapshot) => Choice): () => void {
  const status = document.getElementById('status')!
  const canvas = document.getElementById('screen') as HTMLCanvasElement
  const bridge = orca.plugin as unknown as {
    request(name: string, input?: unknown, options?: { timeoutMs: number }): Promise<unknown>
  }
  // The worker gives up on an open after 8 s; without this an open that hangs would hold on for 30 s.
  const request = ((name: string, input?: unknown) =>
    bridge.request(name, input, name === 'viewer.open' ? { timeoutMs: 10_000 } : undefined)) as Request
  const now = () => performance.now()
  const setTimer = (run: () => void, ms: number) => {
    const timer = setTimeout(run, ms)
    return () => clearTimeout(timer)
  }

  let choice: Choice = { spaceId: null, why: 'Loading…' }
  let followed: string | null = null
  let picture = ''
  /** Opening the page is a person asking; what it follows afterwards is not. */
  let asked = true

  const store = createStore({ request, now, setTimer, onChange: update })
  const player = createPlayer({
    canvas,
    VideoDecoder: window.VideoDecoder,
    EncodedVideoChunk: window.EncodedVideoChunk,
    createImageBitmap: (blob) => createImageBitmap(blob),
    requestAnimationFrame: (run) => requestAnimationFrame(run),
    now,
    onNeedKey: () => client.needKey(),
    onJpegOnly: () => {
      if (followed) client.open(followed, false)
    }
  })
  const client = createViewerClient({
    request,
    now,
    setTimer,
    surface,
    codecs: () => player.codecs(),
    onFrame: (frame) => {
      player.push(frame)
      picture = `${frame.width}×${frame.height} ${frame.codec}, epoch ${frame.epoch}, frame ${frame.seq}`
      render()
    },
    onState: (state) => {
      if (state.kind !== 'live') player.stop() // the canvas keeps its last picture
      render()
    },
    onRev: (rev, sentAt) => store.noteRev(rev, sentAt)
  })

  function viewerWords(): string {
    const state = client.state
    switch (state.kind) {
      case 'live':
        return `Live: ${picture}.`
      case 'connecting':
        return state.stalled ? 'The picture has stopped. Reconnecting…' : 'Connecting to the desktop…'
      case 'ended':
        return state.message || 'Connecting to the desktop…'
      case 'failed':
        return `Can't show the desktop right now. ${state.message ?? ''}`
      case 'closed':
        return ''
    }
  }

  function render(): void {
    const space = store.snapshot?.spaces.find((s) => s.id === choice.spaceId)
    let words: string
    if (store.lost) words = LOST
    else if (choice.spaceId === null) words = choice.why
    else if (!space) words = 'This computer no longer exists.'
    else words = `${space.name}: ${space.status.kind}, control: ${space.lease.owner}. ${viewerWords()}`
    status.textContent = words
  }

  /** Watches the chosen Space. The client itself reopens one that stops and starts again. */
  function follow(snapshot: Snapshot): void {
    client.onSnapshot(snapshot)
    choice = choose(snapshot)
    if (choice.spaceId !== followed) {
      client.close()
      followed = null
    }
    const space = snapshot.spaces.find((s) => s.id === choice.spaceId)
    if (!followed && space?.status.kind === 'running') {
      followed = space.id
      client.open(space.id, asked)
      asked = false
    }
  }

  function update(): void {
    if (store.snapshot) follow(store.snapshot)
    render()
  }

  const seen = () => client.setVisible(document.visibilityState !== 'hidden')
  document.addEventListener('visibilitychange', seen)
  for (const type of ['pointermove', 'pointerdown', 'keydown']) addEventListener(type, () => client.activity())
  addEventListener('pagehide', () => client.dispose())
  orca.plugin.on('state.changed', (snapshot) => store.apply(snapshot))
  orca.plugin.on('viewer.frame', (frame) => client.frame(frame))
  orca.plugin.on('viewer.ended', (event) => client.ended(event))
  seen()
  void store.refresh()
  return update
}
