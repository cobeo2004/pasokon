// Decodes one viewer's frames and draws the newest (ui-plan section 4). Everything it needs from
// the browser is passed in.

import type { Frame, FrameCodec } from '../../../protocol.ts'
import { codecString } from '../../core/viewer/avc.ts'

export type PlayerDeps = {
  canvas: {
    width: number
    height: number
    getContext(kind: '2d', options: { alpha: false }): { drawImage(image: CanvasImageSource, x: number, y: number): void } | null
  }
  VideoDecoder: typeof VideoDecoder | undefined
  EncodedVideoChunk: typeof EncodedVideoChunk | undefined
  createImageBitmap: (blob: Blob) => Promise<ImageBitmap>
  requestAnimationFrame: (run: () => void) => unknown
  now: () => number
  /** The decoder lost its place: ask for a key frame. */
  onNeedKey: () => void
  /** H.264 cannot be used here: reopen the viewer with `codecs()`. */
  onJpegOnly: () => void
  /** A picture has been read that can be shown, though this page may never paint it. */
  onDecoded: () => void
  /** A picture has been put on the canvas. */
  onPainted: () => void
}

const PROBE_CODEC = 'avc1.42E01F'
const QUEUE_LIMIT = 3
const FAILURES_BEFORE_JPEG = 3
const FAILURE_WINDOW_MS = 30_000

// Not yet in the TypeScript library; Orca's Electron has it.
const fromBase64 = (text: string): Uint8Array<ArrayBuffer> =>
  (Uint8Array as unknown as { fromBase64(text: string): Uint8Array<ArrayBuffer> }).fromBase64(text)

type Decoding = {
  decoder: VideoDecoder
  viewerId: string
  epoch: number
  hardware: boolean
  pictures: number
  /** Which frame each picture still to come was made from. */
  order: number[]
}

export function createPlayer(deps: PlayerDeps) {
  const context = deps.canvas.getContext('2d', { alpha: false })
  let active: Decoding | null = null
  let needsKey = true
  let software = false // hardware failed before a first picture, so it is not asked for again
  let jpegOnly = false
  let failures: number[] = []
  let pushed = 0
  let shown = 0
  let pending: VideoFrame | ImageBitmap | null = null
  let pendingSize = { width: 0, height: 0 }
  let paintAsked = false
  let run = 0 // rises on stop, so what finishes late is closed and dropped

  function paint(): void {
    paintAsked = false
    if (!pending) return
    const { width, height } = pendingSize
    // Setting a canvas's size clears it, so only when it changed.
    if (deps.canvas.width !== width) deps.canvas.width = width
    if (deps.canvas.height !== height) deps.canvas.height = height
    context?.drawImage(pending, 0, 0)
    pending.close()
    pending = null
    if (context) deps.onPainted()
  }

  /** Keeps only the newest picture. Superseded ones are closed here, painted or not. */
  function present(image: VideoFrame | ImageBitmap, width: number, height: number, order: number): void {
    if (order < shown) return image.close()
    shown = order
    pending?.close()
    pending = image
    pendingSize = { width, height }
    if (context) deps.onDecoded()
    if (paintAsked) return
    paintAsked = true
    deps.requestAnimationFrame(paint)
  }

  function closeDecoder(): void {
    if (active && active.decoder.state !== 'closed') active.decoder.close()
    active = null
  }

  function lose(): void {
    needsKey = true
    deps.onNeedKey()
  }

  function giveUp(): void {
    jpegOnly = true
    closeDecoder()
    deps.onJpegOnly()
  }

  function failed(which: Decoding): void {
    if (which !== active) return
    closeDecoder()
    if (which.pictures === 0) {
      if (!which.hardware) return giveUp()
      software = true
      return lose()
    }
    const time = deps.now()
    failures = [...failures.filter((at) => time - at < FAILURE_WINDOW_MS), time]
    if (failures.length >= FAILURES_BEFORE_JPEG) giveUp()
    else lose()
  }

  function start(Decoder: typeof VideoDecoder, { viewerId, epoch }: Frame, codec: string): void {
    closeDecoder()
    const decoder = new Decoder({
      output: (image) => {
        if (which !== active) return image.close()
        which.pictures++
        present(image, image.displayWidth, image.displayHeight, which.order.shift() ?? shown)
      },
      error: () => failed(which)
    })
    const which: Decoding = { decoder, viewerId, epoch, hardware: !software, pictures: 0, order: [] }
    active = which
    decoder.configure({
      codec,
      optimizeForLatency: true,
      hardwareAcceleration: which.hardware ? 'prefer-hardware' : 'no-preference'
    })
  }

  function decode(frame: Frame, order: number): void {
    const { VideoDecoder: Decoder, EncodedVideoChunk: Chunk } = deps
    if (jpegOnly || !Decoder || !Chunk) return
    const continues = active !== null && active.viewerId === frame.viewerId && active.epoch === frame.epoch
    if (!frame.key && (needsKey || !continues || active!.decoder.decodeQueueSize > QUEUE_LIMIT)) return lose()
    const data = fromBase64(frame.data)
    try {
      if (!continues) {
        const codec = codecString(data)
        if (!codec) return lose()
        start(Decoder, frame, codec)
      }
      if (!active) return
      active.order.push(order)
      active.decoder.decode(new Chunk({ type: frame.key ? 'key' : 'delta', timestamp: frame.timestampUs, data }))
      needsKey = false
    } catch {
      if (active) failed(active)
    }
  }

  function decodeStill(frame: Frame, order: number): void {
    const mine = run
    needsKey = true // an H.264 delta cannot build on a still picture
    deps.createImageBitmap(new Blob([fromBase64(frame.data)], { type: 'image/jpeg' })).then(
      (image) => {
        if (mine !== run) return image.close()
        present(image, image.width, image.height, order)
      },
      () => {} // one unreadable still: the next replaces it
    )
  }

  return {
    /** What to offer in `viewer.open`. */
    async codecs(): Promise<FrameCodec[]> {
      if (jpegOnly || !deps.VideoDecoder) return ['jpeg']
      try {
        const { supported } = await deps.VideoDecoder.isConfigSupported({ codec: PROBE_CODEC })
        return supported ? ['h264', 'jpeg'] : ['jpeg']
      } catch {
        return ['jpeg']
      }
    },

    /** One frame of the current viewer, already past the frame gate. */
    push(frame: Frame): void {
      const order = ++pushed
      if (frame.codec === 'jpeg') decodeStill(frame, order)
      else decode(frame, order)
    },

    /** The viewer ended: closes the decoder and every picture. The canvas keeps what it shows. */
    stop(): void {
      run++
      closeDecoder()
      pending?.close()
      pending = null
      needsKey = true
    }
  }
}
