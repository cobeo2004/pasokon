import { assert, test } from 'orca/testing'
import type { Frame } from '../../protocol.ts'
import type { Posts } from '../posts.ts'
import { createFrameSender } from './frames.ts'
import type { FrameRecord } from './records.ts'

function record(over: Partial<FrameRecord> = {}): FrameRecord {
  return {
    type: 'frame', epoch: 1, codec: 'h264', key: true,
    width: 960, height: 600, timestampUs: 123,
    payload: new Uint8Array([1, 2, 3]),
    ...over
  }
}

function sender(answer: boolean[] = []) {
  const frames: Frame[] = []
  let asks = 0
  const posts = {
    state() {}, ended() {}, mayPostNow() { return true },
    frame(frame: Frame) {
      const next = answer.shift() ?? true
      if (next) frames.push(frame)
      return next
    }
  } as unknown as Posts
  const f = createFrameSender({
    viewerId: 'v1', panel: 'panel', startSeq: 0, posts,
    askKey: () => { asks += 1 }
  })
  return { f, frames, asks: () => asks }
}

test('a daemon frame becomes the posted Frame with base64, and seq rises only for posted frames', () => {
  const { f, frames } = sender()
  f.send(record({ payload: new Uint8Array([104, 105]) }))
  assert.equal(f.seq(), 1)
  assert.deepEqual(frames[0], {
    viewerId: 'v1', epoch: 1, seq: 1, codec: 'h264', key: true,
    width: 960, height: 600, timestampUs: 123, data: 'aGk='
  })
  const dropped = sender([true, false, true])
  dropped.f.send(record())
  dropped.f.send(record())
  dropped.f.send(record())
  assert.deepEqual(dropped.frames.map((frame) => frame.seq), [1, 2])
  assert.equal(dropped.f.seq(), 2)
})

test('after dropping an H.264 frame, nothing goes out until a key frame, and a key frame is asked for', () => {
  const { f, frames, asks } = sender([true, false])
  f.send(record({ key: true }))
  f.send(record({ key: false, payload: new Uint8Array([4]) }))
  assert.equal(frames.length, 1)
  assert.equal(asks(), 1)
  f.send(record({ key: false, payload: new Uint8Array([5]) }))
  assert.equal(frames.length, 1, 'dropped while waiting for a key frame')
  assert.equal(f.seq(), 1)
  f.send(record({ key: true, payload: new Uint8Array([6]) }))
  assert.equal(frames.length, 2)
  assert.deepEqual([frames[1]!.seq, frames[1]!.key], [2, true])
  f.send(record({ key: false, payload: new Uint8Array([7]) }))
  assert.equal(frames.length, 3, 'deltas go again after the key frame')
  assert.equal(frames[2]!.seq, 3)
})

test('a dropped JPEG is just dropped: no key wait and no key request', () => {
  const { f, frames, asks } = sender([false, true])
  f.send(record({ codec: 'jpeg', key: true }))
  assert.equal(frames.length, 0)
  assert.equal(asks(), 0)
  f.send(record({ codec: 'jpeg', key: true }))
  assert.equal(frames.length, 1)
  assert.deepEqual([frames[0]!.seq, frames[0]!.codec], [1, 'jpeg'])
})

test('a 184,320-byte frame stays under 256 KiB as a whole post', () => {
  const { f, frames } = sender()
  const payload = new Uint8Array(184_320)
  payload.fill(7)
  f.send(record({ payload, width: 1600, height: 1000, timestampUs: 9_000_000 }))
  const posted = frames[0]!
  assert.equal(posted.data.length, 245_760)
  assert.ok(JSON.stringify(posted).length < 256 * 1024)
})
