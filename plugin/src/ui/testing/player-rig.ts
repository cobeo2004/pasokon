import { fakeClock } from './fake-clock.ts'
import { frame } from './frames.ts'
import { fakeWebCodecs } from './webcodecs.ts'
import { createPlayer, type PlayerDeps } from '../view/screen/player.ts'

const base64 = (...values: number[]) => btoa(String.fromCharCode(...values))
export const KEY = base64(0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x28, 0, 0, 1, 0x65, 0x88)
const DELTA = base64(0, 0, 0, 1, 0x41, 0x9a)

export const key = (seq: number, epoch = 1) => frame(seq, { key: true, data: KEY, epoch })
export const delta = (seq: number, epoch = 1) => frame(seq, { data: DELTA, epoch })
export const jpeg = (seq: number) => frame(seq, { codec: 'jpeg', key: true, data: base64(0xff, 0xd8) })

export function rig(over: Partial<PlayerDeps> = {}) {
  const web = fakeWebCodecs()
  const clock = fakeClock()
  const events: string[] = []
  const player = createPlayer({
    canvas: web.canvas,
    VideoDecoder: web.FakeDecoder as unknown as PlayerDeps['VideoDecoder'],
    EncodedVideoChunk: web.EncodedVideoChunk as unknown as PlayerDeps['EncodedVideoChunk'],
    createImageBitmap: web.createImageBitmap as unknown as PlayerDeps['createImageBitmap'],
    requestAnimationFrame: web.requestAnimationFrame,
    now: clock.now,
    onNeedKey: () => events.push('needKey'),
    onJpegOnly: () => events.push('jpegOnly'),
    onDecoded: () => {},
    onPainted: () => events.push('painted'),
    ...over
  })
  const decoder = () => web.decoders.at(-1)!
  return { web, clock, events, player, decoder }
}
