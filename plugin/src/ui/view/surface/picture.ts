// One surface's picture: its viewer client and its player, wired to each other (ui-plan section 4).

import { createViewerClient } from '../../core/viewer/viewer-client.ts'
import { createPlayer } from '../screen/player.ts'

type ClientDeps = Parameters<typeof createViewerClient>[0]

export function createPicture({
  view,
  canvas,
  followed,
  onState,
  ...deps
}: Omit<ClientDeps, 'codecs' | 'onFrame'> & {
  view: Window & typeof globalThis
  canvas: HTMLCanvasElement
  /** The Space the client was last opened for. */
  followed: () => string | null
}) {
  const player = createPlayer({
    canvas,
    VideoDecoder: view.VideoDecoder,
    EncodedVideoChunk: view.EncodedVideoChunk,
    createImageBitmap: (blob) => view.createImageBitmap(blob),
    requestAnimationFrame: (run) => view.requestAnimationFrame(run),
    now: deps.now,
    onDecoded: () => client.decoded(),
    onPainted: () => client.painted(),
    onNeedKey: () => client.needKey(),
    onJpegOnly: () => {
      const spaceId = followed()
      if (spaceId) client.open(spaceId, false)
    }
  })

  const client = createViewerClient({
    ...deps,
    codecs: () => player.codecs(),
    onFrame: (frame) => player.push(frame),
    onState: (state) => {
      if (state.kind !== 'live') player.stop() // the canvas keeps its last picture
      onState(state)
    }
  })

  return { client, player }
}
