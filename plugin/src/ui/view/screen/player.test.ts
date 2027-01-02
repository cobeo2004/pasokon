import { assert, test } from 'orca/testing'
import { settle } from '../../testing/fake-clock.ts'
import { frame } from '../../testing/frames.ts'
import { delta, jpeg, key, KEY, rig } from '../../testing/player-rig.ts'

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

test('each picture put on the canvas is told once, after it is drawn', async () => {
  const drawnThen: number[] = []
  const r = rig({ onPainted: () => void drawnThen.push(r.web.drawn.length) })
  r.player.push(key(1))
  r.decoder().output()
  assert.deepEqual(drawnThen, [])
  r.web.paint()
  r.web.paint()
  assert.deepEqual(drawnThen, [1])
  r.player.push(jpeg(2))
  r.web.bitmap()
  await settle()
  r.web.paint()
  assert.deepEqual(drawnThen, [1, 2])
})

test('each picture that can be shown is told as read, before any paint, and a stale one is not', async () => {
  let read = 0
  const r = rig({ onDecoded: () => void read++ })
  r.player.push(key(1))
  r.decoder().output()
  r.decoder().output()
  assert.equal(read, 2)
  r.player.push(jpeg(2))
  r.player.push(jpeg(3))
  r.web.bitmap(1) // the newer is ready first
  await settle()
  r.web.bitmap()
  await settle()
  assert.equal(read, 3)
})

test('with no 2D context nothing is drawn, so nothing is told', () => {
  let read = 0
  const r = rig({ canvas: { width: 0, height: 0, getContext: () => null }, onDecoded: () => void read++ })
  r.player.push(key(1))
  const picture = r.decoder().output()
  r.web.paint()
  assert.deepEqual([r.events, read], [[], 0])
  assert.equal(picture.closes, 1)
})

test('a picture dropped by stop between its arrival and its paint is never told', () => {
  const r = rig()
  r.player.push(key(1))
  r.decoder().output()
  r.player.stop()
  r.web.paint()
  assert.deepEqual(r.web.drawn, [])
  assert.deepEqual(r.events, [])
})
