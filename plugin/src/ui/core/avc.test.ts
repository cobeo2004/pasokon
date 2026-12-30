import { assert, test } from 'orca/testing'
import { codecString } from './avc.ts'

const bytes = (...values: number[]) => new Uint8Array(values)

test('reads the SPS after a 4-byte start code, past the access unit delimiter', () => {
  const unit = bytes(0, 0, 0, 1, 0x09, 0x10, 0, 0, 0, 1, 0x67, 0x42, 0xc0, 0x28, 0xd9, 0x00)
  assert.equal(codecString(unit), 'avc1.42C028')
})

test('reads the SPS after a 3-byte start code', () => {
  assert.equal(codecString(bytes(0, 0, 1, 0x67, 0x64, 0x00, 0x28)), 'avc1.640028')
})

test('any nal_ref_idc counts, and a one-digit byte is padded', () => {
  assert.equal(codecString(bytes(0, 0, 1, 0x27, 0x4d, 0x00, 0x0a)), 'avc1.4D000A')
})

test('a delta frame has no SPS', () => {
  assert.equal(codecString(bytes(0, 0, 0, 1, 0x09, 0x30, 0, 0, 1, 0x41, 0x9a, 0x20, 0x67, 0x42)), null)
})

test('a byte that looks like an SPS header but follows no start code is not one', () => {
  assert.equal(codecString(bytes(0x67, 0x42, 0xc0, 0x28)), null)
  assert.equal(codecString(bytes(0, 1, 0x67, 0x42, 0xc0, 0x28)), null)
})

test('an SPS cut short answers null', () => {
  assert.equal(codecString(bytes(0, 0, 1, 0x67, 0x42, 0xc0)), null)
  assert.equal(codecString(bytes(0, 0, 1)), null)
  assert.equal(codecString(bytes()), null)
})
