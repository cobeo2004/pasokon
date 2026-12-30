import { assert, test } from 'orca/testing'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { frame } from '../../testing/frames.ts'
import { fakeWebCodecs } from '../../testing/webcodecs.ts'
import { createPlayer, type PlayerDeps } from './player.ts'

const base64 = (...values: number[]) => btoa(String.fromCharCode(...values))
const KEY = base64(0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x28, 0, 0, 1, 0x65, 0x88)
const DELTA = base64(0, 0, 0, 1, 0x41, 0x9a)

const key = (seq: number, epoch = 1) => frame(seq, { key: true, data: KEY, epoch })
const delta = (seq: number, epoch = 1) => frame(seq, { data: DELTA, epoch })
const jpeg = (seq: number) => frame(seq, { codec: 'jpeg', key: true, data: base64(0xff, 0xd8) })

function rig(over: Partial<PlayerDeps> = {}) {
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
    ...over
  })
  const decoder = () => web.decoders.at(-1)!
  return { web, clock, events, player, decoder }
}

test('a key frame configures the decoder from its SPS, for latency and on hardware', () => {
  const r = rig()
  r.player.push(key(1))
  assert.deepEqual(r.decoder().config, {
    codec: 'avc1.42C028',
    optimizeForLatency: true,
    hardwareAcceleration: 'prefer-hardware'
  })
  r.player.push(delta(2))
  assert.deepEqual(
    r.decoder().chunks.map((c) => [c.type, c.timestamp]),
    [['key', 1000], ['delta', 2000]]
  )
  assert.deepEqual([...r.decoder().chunks[0]!.data], [...atob(KEY)].map((c) => c.charCodeAt(0)))
  assert.equal(r.web.decoders.length, 1)
})

test('the picture is drawn in the next animation frame, at its own size, then closed', () => {
  const r = rig()
  r.player.push(key(1))
  const shown = r.decoder().output(960, 600)
  assert.equal(r.web.drawn.length, 0)
  r.web.paint()
  assert.deepEqual(r.web.drawn, [shown])
  assert.deepEqual([r.web.canvas.width, r.web.canvas.height], [960, 600])
  assert.deepEqual(r.web.canvas.contextOptions, { alpha: false })
  assert.equal(shown.closes, 1)
})

test('a superseded picture is closed as soon as the next one arrives', () => {
  const r = rig()
  r.player.push(key(1))
  r.player.push(delta(2))
  const first = r.decoder().output()
  const second = r.decoder().output()
  assert.equal(first.closes, 1, 'closed in the output callback, before any paint')
  assert.equal(second.closes, 0)
  r.web.paint()
  assert.deepEqual(r.web.drawn, [second])
  assert.equal(second.closes, 1)
})

test('a new epoch closes the old decoder and configures a new one at its key frame', () => {
  const r = rig()
  r.player.push(key(1))
  const old = r.decoder()
  r.player.push(delta(2, 2))
  assert.equal(old.chunks.length, 1, 'a delta of the new epoch is not for the old decoder')
  assert.deepEqual(r.events, ['needKey'])
  r.player.push(key(3, 2))
  assert.equal(old.state, 'closed')
  assert.equal(r.web.decoders.length, 2)
})

test('a delta with no key frame before it asks for one', () => {
  const r = rig()
  r.player.push(delta(1))
  assert.equal(r.web.decoders.length, 0)
  assert.deepEqual(r.events, ['needKey'])
})

test('when more than 3 frames wait to be decoded it skips to the next key frame', () => {
  const r = rig()
  r.player.push(key(1))
  r.decoder().decodeQueueSize = 3
  r.player.push(delta(2))
  assert.equal(r.decoder().chunks.length, 2)
  r.decoder().decodeQueueSize = 4
  r.player.push(delta(3))
  r.decoder().decodeQueueSize = 0
  r.player.push(delta(4))
  assert.equal(r.decoder().chunks.length, 2, 'nothing until a key frame')
  assert.deepEqual(r.events, ['needKey', 'needKey'])
  r.player.push(key(5))
  r.player.push(delta(6))
  assert.equal(r.decoder().chunks.length, 4)
  assert.equal(r.web.decoders.length, 1)
})

test('hardware failing before its first picture is retried in software', () => {
  const r = rig()
  r.player.push(key(1))
  r.decoder().fail()
  assert.deepEqual(r.events, ['needKey'])
  r.player.push(key(2))
  assert.equal(r.decoder().config.hardwareAcceleration, 'no-preference')
  const shown = r.decoder().output()
  r.web.paint()
  assert.deepEqual(r.web.drawn, [shown])
  r.player.push(key(3, 2))
  assert.equal(r.decoder().config.hardwareAcceleration, 'no-preference', 'hardware is not tried again')
})

test('software failing too switches to JPEG for the life of the player', async () => {
  const r = rig()
  r.player.push(key(1))
  r.decoder().fail()
  r.player.push(key(2))
  r.decoder().fail()
  assert.deepEqual(r.events, ['needKey', 'jpegOnly'])
  assert.deepEqual(await r.player.codecs(), ['jpeg'])
  r.player.stop()
  r.player.push(key(3, 2))
  assert.equal(r.web.decoders.length, 2)
})

test('a later software decoder that fails before a first picture goes to JPEG too', () => {
  const r = rig()
  r.player.push(key(1))
  r.decoder().fail() // hardware
  r.player.push(key(2))
  r.decoder().output()
  r.player.push(key(3, 2))
  r.decoder().fail()
  assert.ok(r.events.includes('jpegOnly'))
})

test('a later error rebuilds from the next key frame', () => {
  const r = rig()
  r.player.push(key(1))
  r.decoder().output()
  r.decoder().fail()
  r.player.push(delta(2))
  assert.equal(r.web.decoders.length, 1)
  r.player.push(key(3))
  assert.equal(r.web.decoders.length, 2)
  assert.equal(r.decoder().config.hardwareAcceleration, 'prefer-hardware')
})

test('three failures in 30 s switch to JPEG', async () => {
  const r = rig()
  for (let i = 0; i < 3; i++) {
    assert.ok(!r.events.includes('jpegOnly'))
    r.player.push(key(i))
    r.decoder().output()
    r.decoder().fail()
    await r.clock.advance(14_000)
  }
  assert.ok(r.events.includes('jpegOnly'))
  assert.deepEqual(await r.player.codecs(), ['jpeg'])
})

test('failures spread further apart than 30 s do not', async () => {
  const r = rig()
  for (let i = 0; i < 5; i++) {
    r.player.push(key(i))
    r.decoder().output()
    r.decoder().fail()
    await r.clock.advance(16_000)
  }
  assert.ok(!r.events.includes('jpegOnly'))
})

test('a decoder that refuses its first chunk counts as a failure', () => {
  const r = rig()
  r.web.FakeDecoder.prototype.decode = () => {
    throw new Error('refused')
  }
  r.player.push(key(1))
  r.player.push(key(2))
  assert.deepEqual(r.events, ['needKey', 'jpegOnly'])
})

test('a JPEG is drawn, and an older one that finishes late is not', async () => {
  const r = rig()
  r.player.push(jpeg(1))
  r.player.push(jpeg(2))
  const newer = r.web.bitmap(1)
  await settle()
  const older = r.web.bitmap(0)
  await settle()
  r.web.paint()
  assert.deepEqual(r.web.drawn, [newer])
  assert.deepEqual([newer.closes, older.closes], [1, 1])
})

test('after JPEG, H.264 starts again from a key frame', () => {
  const r = rig()
  r.player.push(key(1))
  r.player.push(jpeg(2))
  r.player.push(delta(3))
  assert.equal(r.decoder().chunks.length, 1)
  assert.deepEqual(r.events, ['needKey'])
})

test('a JPEG the browser cannot read is passed over', async () => {
  const r = rig({ createImageBitmap: () => Promise.reject(new Error('bad picture')) })
  r.player.push(jpeg(1))
  await settle()
  assert.deepEqual(r.events, [])
})

test('after stop every picture is closed and nothing draws', async () => {
  const r = rig()
  r.player.push(key(1))
  r.player.push(delta(2))
  const waiting = r.decoder().output()
  r.player.push(jpeg(3))
  const decoder = r.decoder()
  r.player.stop()
  assert.equal(waiting.closes, 1)
  assert.equal(decoder.state, 'closed')
  decoder.output() // a picture that was already on its way
  r.web.bitmap()
  await settle()
  r.web.paint()
  assert.deepEqual(r.web.drawn, [])
  assert.deepEqual(r.web.unclosed(), [])
  assert.deepEqual(r.web.closedTwice(), [])
  assert.deepEqual(r.events, [])
})

test('the player starts again after stop, from a key frame', () => {
  const r = rig()
  r.player.push(key(1))
  r.player.stop()
  r.player.push(delta(2))
  assert.equal(r.web.decoders.length, 1)
  r.player.push(key(3))
  const shown = r.decoder().output()
  r.web.paint()
  assert.deepEqual(r.web.drawn, [shown])
})

test('when the animation frame never comes only the newest picture stays open', () => {
  const r = rig()
  r.player.push(key(1))
  for (let seq = 2; seq <= 50; seq++) {
    r.player.push(delta(seq))
    r.decoder().output()
  }
  assert.equal(r.web.unclosed().length, 1)
  r.player.stop()
  assert.deepEqual(r.web.unclosed(), [])
})

test('it offers h264 only when the decoder says yes', async () => {
  const r = rig()
  assert.deepEqual(await r.player.codecs(), ['h264', 'jpeg'])
  r.web.FakeDecoder.supported = false
  assert.deepEqual(await r.player.codecs(), ['jpeg'])
  assert.deepEqual(await rig({ VideoDecoder: undefined }).player.codecs(), ['jpeg'])
})

test('another viewer gets its own decoder, though its epochs start again', () => {
  const r = rig()
  r.player.push(key(1))
  const old = r.decoder()
  r.player.push({ ...key(1), viewerId: 'v2' })
  assert.equal(r.web.decoders.length, 2)
  assert.equal(old.state, 'closed')
  r.player.push({ ...delta(2), viewerId: 'v1' })
  assert.deepEqual(r.events, ['needKey'], 'a delta that does not follow asks for a key frame')
  assert.equal(r.decoder().chunks.length, 1)
})
