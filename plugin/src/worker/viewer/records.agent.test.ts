import { assert, test } from 'orca/testing'
import { createRecordReader } from './records.ts'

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

const opened = encode({ type: 'opened', viewerId: 'v1' })

const move = { seq: 1, at: 100, kind: 'move', x: 0.5, y: 0.25 }
const drag = { seq: 2, at: 200, kind: 'drag', x: 0, y: 1, toX: 1, toY: 0 }
const type = { seq: 3, at: 300, kind: 'type', x: null, y: null }

test('agent records keep only the known fields and every valid shape', () => {
  const actions = [
    { ...move, text: 'secret', key: 'Enter', selector: '#secret', extra: true },
    drag,
    type
  ]
  const reader = createRecordReader()
  const records = reader.push(join([
    opened,
    encode({ type: 'agent', actions }),
    encode({ type: 'agent', actions: [] })
  ]))
  assert.equal(reader.failed(), false)
  assert.deepEqual(records, [
    { type: 'opened', viewerId: 'v1' },
    { type: 'agent', actions: [move, drag, type] },
    { type: 'agent', actions: [] }
  ])
  assert.equal(Object.keys((records[1] as { actions: object[] }).actions[0]!).length, 5)
})

test('at most 16 actions, whole seq and at, known kinds and unit or null places', () => {
  const sixteen = Array.from({ length: 16 }, (_, i) => ({ ...move, seq: i + 1 }))
  const cap = createRecordReader()
  assert.equal(cap.push(join([opened, encode({ type: 'agent', actions: sixteen })])).length, 2)
  const bad: unknown[] = [
    { type: 'agent' },
    { type: 'agent', actions: 'nope' },
    { type: 'agent', actions: [...sixteen, { ...move, seq: 17 }] },
    { type: 'agent', actions: [{ ...move, seq: -1 }] },
    { type: 'agent', actions: [{ ...move, seq: 1.5 }] },
    { type: 'agent', actions: [{ ...move, seq: '1' }] },
    { type: 'agent', actions: [{ ...move, at: -1 }] },
    { type: 'agent', actions: [{ ...move, at: 1.5 }] },
    { type: 'agent', actions: [{ ...move, at: '1' }] },
    { type: 'agent', actions: [{ ...move, kind: 'bogus' }] },
    { type: 'agent', actions: [{ ...move, kind: 5 }] },
    { type: 'agent', actions: [{ ...move, x: 1.1 }] },
    { type: 'agent', actions: [{ ...move, y: -0.1 }] },
    { type: 'agent', actions: [{ ...move, x: '0.5' }] },
    { type: 'agent', actions: [{ ...move, x: null }] },
    { type: 'agent', actions: [{ ...move, y: null }] },
    { type: 'agent', actions: [{ ...drag, toX: undefined }] },
    { type: 'agent', actions: [{ ...move, toX: 1, toY: 0 }] },
    { type: 'agent', actions: [{ ...drag, toX: 1.1 }] },
    { type: 'agent', actions: [{ ...drag, toY: '0' }] },
    { type: 'agent', actions: [{ ...drag, toX: null }] },
    { type: 'agent', actions: [{ ...move, seq: 1 }, null] }
  ]
  for (const header of bad) {
    const reader = createRecordReader()
    const records = reader.push(join([opened, encode(header)]))
    assert.equal(records.length, 1, JSON.stringify(header))
    assert.equal(reader.failed(), true, JSON.stringify(header))
  }
})

test('an agent record needs payload length 0 and must not come before opened', () => {
  const withPayload = createRecordReader()
  withPayload.push(join([opened, encode({ type: 'agent', actions: [move] }, new Uint8Array([1]))]))
  assert.equal(withPayload.failed(), true)

  const first = createRecordReader()
  first.push(encode({ type: 'agent', actions: [move] }))
  assert.equal(first.failed(), true)

  const dragWithoutEnd = { seq: 1, at: 1, kind: 'drag', x: 0.5, y: 0.5 }
  const reader = createRecordReader()
  const records = reader.push(join([opened, encode({ type: 'agent', actions: [dragWithoutEnd] })]))
  assert.equal(reader.failed(), false)
  assert.deepEqual(records[1], { type: 'agent', actions: [dragWithoutEnd] })

  const withBothEnds = createRecordReader()
  const onlyOne = createRecordReader()
  withBothEnds.push(join([opened, encode({ type: 'agent', actions: [drag] })]))
  onlyOne.push(join([opened, encode({ type: 'agent', actions: [{ ...drag, toY: undefined }] })]))
  assert.equal(withBothEnds.failed(), false)
  assert.equal(onlyOne.failed(), true)
})
