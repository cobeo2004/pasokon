import { assert, test } from 'orca/testing'
import { LIMITS } from '../../src/protocol.ts'
import { codecString } from '../../src/ui/core/viewer/avc.ts'
import { accessUnits, readRecording } from './recording.ts'

/** The NAL unit types in these bytes, in order. */
function nalTypes(bytes: Uint8Array): number[] {
  const types: number[] = []
  for (let i = 0; i + 3 < bytes.length; i++) {
    if (bytes[i] === 0 && bytes[i + 1] === 0 && bytes[i + 2] === 1) types.push(bytes[i + 3]! & 0x1f)
  }
  return types
}

/** A NAL unit of this type; `first` is whether a slice is a picture's first. */
const nal = (type: number, first = true) => [0, 0, 0, 1, 0x60 | type, first ? 0x88 : 0x40, 0x21]

test('a unit starts at a delimiter, SPS or PPS after picture data, or at a first slice', () => {
  const sps = nal(7)
  const pps = nal(8)
  const stream = [
    [...sps, ...pps, ...nal(5), ...nal(5, false)],
    [...nal(1), ...nal(1, false)],
    [...nal(9), ...nal(1)],
    [...sps, ...pps, ...nal(5)]
  ]
  const units = accessUnits(Uint8Array.from(stream.flat()))
  assert.deepEqual(units.map((u) => [...u.bytes]), stream)
  assert.deepEqual(units.map((u) => u.key), [true, false, false, true])
})

test('the recording starts with a key frame that carries its SPS and PPS', () => {
  const [first, ...rest] = accessUnits(readRecording())
  assert.deepEqual(nalTypes(first!.bytes), [7, 8, 5])
  assert.equal(first!.key, true)
  assert.equal(codecString(first!.bytes), 'avc1.42C01F')
  assert.ok(rest.every((unit) => !unit.key))
})

test('the units add up to the file, one picture each, about 7 a second for 5 s', () => {
  const file = readRecording()
  const units = accessUnits(file)
  assert.equal(file.length, 561_498)
  assert.deepEqual(units.flatMap((u) => [...u.bytes]), [...file])
  assert.ok(units.length >= 30 && units.length <= 45, `${units.length} units`)
  assert.ok(units.every((u) => nalTypes(u.bytes).filter((type) => type === 1 || type === 5).length === 1))
  assert.ok(units.every((u) => u.bytes.length <= LIMITS.maxFrameBytes), 'each fits a post')
})
