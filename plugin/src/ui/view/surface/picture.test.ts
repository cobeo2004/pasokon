// The player and the viewer client together: live begins with the first picture on the canvas.

import { assert, test } from 'orca/testing'
import type { Frame, FrameCodec } from '../../../protocol.ts'
import { done } from '../../core/result.ts'
import type { Request } from '../../core/state/store.ts'
import { fakeClock, settle } from '../../testing/fake-clock.ts'
import { jpeg, key } from '../../testing/player-rig.ts'
import { fakeWebCodecs } from '../../testing/webcodecs.ts'
import { createPicture } from './picture.ts'

function rig() {
  const web = fakeWebCodecs()
  const clock = fakeClock(1000)
  let viewers = 0
  const offered: FrameCodec[][] = []
  const request = (name: string, input: { codecs: FrameCodec[] }) => {
    if (name === 'viewer.heartbeat') return Promise.resolve({ rev: 1, viewer: 'live' })
    if (name !== 'viewer.open') return Promise.resolve(done(null))
    offered.push(input.codecs)
    return Promise.resolve(done({ viewerId: `v${++viewers}` }))
  }
  const { client } = createPicture({
    view: {
      VideoDecoder: web.FakeDecoder,
      EncodedVideoChunk: web.EncodedVideoChunk,
      createImageBitmap: web.createImageBitmap,
      requestAnimationFrame: web.requestAnimationFrame
    } as never,
    canvas: web.canvas as never,
    followed: () => 'app',
    request: request as unknown as Request,
    now: clock.now,
    setTimer: clock.setTimer,
    surface: 'panel',
    onState() {},
    onRev() {},
    onUnanswered() {}
  })
  return {
    web,
    clock,
    client,
    offered,
    state: () => client.state.kind,
    async open() {
      client.open('app', true)
      await settle()
    },
    /** A frame for whichever viewer is open now. */
    async send(frame: Frame) {
      client.frame({ ...frame, viewerId: `v${viewers}` })
      await settle()
    }
  }
}

test('H.264 whose first decoders fail before a picture stays connecting until a JPEG is painted', async () => {
  const r = rig()
  await r.open()
  await r.send(key(1))
  assert.equal(r.state(), 'connecting')
  r.web.decoders.at(-1)!.fail() // on hardware
  await r.send(key(2))
  assert.equal(r.state(), 'connecting')
  r.web.decoders.at(-1)!.fail() // and without: stills only
  await settle()
  assert.deepEqual(r.offered, [['h264', 'jpeg'], ['jpeg']])
  await r.send(jpeg(1))
  r.web.bitmap()
  await settle()
  assert.equal(r.state(), 'connecting')
  r.web.paint()
  assert.equal(r.state(), 'live')
})

test('a picture still to be painted goes with its viewer, and does not make the next one live', async () => {
  const r = rig()
  await r.open()
  await r.send(jpeg(1))
  r.web.bitmap()
  await settle()
  await r.open()
  r.web.paint()
  assert.deepEqual(r.web.drawn, [])
  assert.equal(r.state(), 'connecting')
})

test('a page whose animation frames are held reads its pictures and never fails for that', async () => {
  const r = rig()
  await r.open()
  for (let seq = 1; seq <= 30; seq++) {
    await r.send(jpeg(seq))
    r.web.bitmap()
    await r.clock.advance(2000)
  }
  assert.deepEqual([r.state(), r.offered.length], ['connecting', 1])
  r.web.paint()
  assert.equal(r.state(), 'live')
})

test('the way down to JPEG still works inside the 10 s a picture has to be read', async () => {
  const r = rig()
  await r.open()
  let seq = 0
  for (const on of ['hardware', 'software']) {
    for (let i = 0; i < 2; i++) {
      await r.send(key(++seq))
      await r.clock.advance(2000)
    }
    r.web.decoders.at(-1)!.fail() // 4 s without a picture, then 8
    await settle()
    assert.equal(r.offered.length, on === 'hardware' ? 1 : 2, on)
  }
  assert.deepEqual(r.offered, [['h264', 'jpeg'], ['jpeg']])
  for (let i = 0; i < 8; i++) {
    await r.send(jpeg(++seq))
    r.web.bitmap()
    await settle()
    r.web.paint()
    await r.clock.advance(2000)
  }
  assert.deepEqual([r.state(), r.offered.length], ['live', 2])
})
