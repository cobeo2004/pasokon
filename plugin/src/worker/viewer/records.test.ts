import { assert, test } from 'orca/testing'
import { createRecordReader, MAX_HEADER_BYTES, MAX_PAYLOAD_BYTES } from './records.ts'

function encode(header: unknown, payload: Uint8Array = new Uint8Array(0)): Uint8Array {
  const headerBytes = new TextEncoder().encode(JSON.stringify(header))
  const out = new Uint8Array(8 + headerBytes.length + payload.length)
  const view = new DataView(out.buffer)
  view.setUint32(0, headerBytes.length, false)
  view.setUint32(4, payload.length, false)
  out.set(headerBytes, 8)
  out.set(payload, 8 + headerBytes.length)
  return out
}

const join = (parts: Uint8Array[]): Uint8Array => {
  const out = new Uint8Array(parts.reduce((sum, part) => sum + part.length, 0))
  let at = 0
  for (const part of parts) {
    out.set(part, at)
    at += part.length
  }
  return out
}

const frameHeader = {
  type: 'frame',
  epoch: 2,
  codec: 'h264',
  key: true,
  width: 960,
  height: 600,
  timestampUs: 1234
}
const stream = join([
  encode({ type: 'opened', viewerId: 'v1' }),
  encode(frameHeader, new Uint8Array([1, 2, 3, 4])),
  encode({ type: 'ended', why: 'closing' })
])

test('records cut at every single byte are read back in order', () => {
  const reader = createRecordReader()
  const records = []
  for (let i = 0; i < stream.length; i++) records.push(...reader.push(stream.subarray(i, i + 1)))
  assert.equal(reader.failed(), false)
  assert.deepEqual(records.map((record) => record.type), ['opened', 'frame', 'ended'])
  assert.deepEqual(records[0], { type: 'opened', viewerId: 'v1' })
  assert.deepEqual(records[1], { ...frameHeader, type: 'frame', payload: new Uint8Array([1, 2, 3, 4]) })
  assert.deepEqual(records[2], { type: 'ended', why: 'closing' })
})

test('several records in one chunk come out together', () => {
  const reader = createRecordReader()
  const records = reader.push(stream)
  assert.equal(reader.failed(), false)
  assert.deepEqual(records.map((record) => record.type), ['opened', 'frame', 'ended'])
  assert.deepEqual(Array.from((records[1] as { payload: Uint8Array }).payload), [1, 2, 3, 4])
})

test('a header over 4 KiB or a payload over 184,320 bytes fails the stream', () => {
  const longHeader = new Uint8Array(8)
  const headerView = new DataView(longHeader.buffer)
  headerView.setUint32(0, MAX_HEADER_BYTES + 1, false)
  headerView.setUint32(4, 0, false)
  const reader = createRecordReader()
  assert.deepEqual(reader.push(longHeader), [])
  assert.equal(reader.failed(), true)

  const longPayload = new Uint8Array(8)
  const payloadView = new DataView(longPayload.buffer)
  payloadView.setUint32(0, 2, false)
  payloadView.setUint32(4, MAX_PAYLOAD_BYTES + 1, false)
  const second = createRecordReader()
  assert.deepEqual(second.push(longPayload), [])
  assert.equal(second.failed(), true)

  const max = createRecordReader()
  max.push(encode({ type: 'opened', viewerId: 'v' }))
  const payload = new Uint8Array(MAX_PAYLOAD_BYTES)
  const records = max.push(encode(frameHeader, payload))
  assert.equal(max.failed(), false)
  assert.equal((records[0] as { payload: Uint8Array }).payload.length, MAX_PAYLOAD_BYTES)
})

test('broken JSON, an unknown shape, a changed opened and a first record that is not opened fail', () => {
  const broken = new Uint8Array(8 + 1)
  const brokenView = new DataView(broken.buffer)
  brokenView.setUint32(0, 1, false)
  brokenView.setUint32(4, 0, false)
  broken[8] = 0x7b
  const reader = createRecordReader()
  assert.deepEqual(reader.push(broken), [])
  assert.equal(reader.failed(), true)

  for (const bad of [
    encode({ ...frameHeader }),
    encode({ type: 'bogus' }),
    encode({ type: 'opened', viewerId: 5 }),
    encode({ ...frameHeader, epoch: -1 })
  ]) {
    const r = createRecordReader()
    assert.deepEqual(r.push(bad), [], JSON.stringify(bad))
    assert.equal(r.failed(), true)
  }

  const opened = createRecordReader()
  assert.equal(opened.push(encode({ type: 'opened', viewerId: 'v' })).length, 1)
  assert.deepEqual(opened.push(encode({ type: 'opened', viewerId: 'again' })), [])
  assert.equal(opened.failed(), true)
})
