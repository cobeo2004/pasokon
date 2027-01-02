// A real desktop as Cua encoded it: raw H.264 Annex B, 960x600, 5 s, with its only key frame at the
// start. It shows a local test page. Only the fixture splits it; the UI is sent whole access units.

import { readFileSync } from 'node:fs'

export const RECORDING_SIZE = { width: 960, height: 600 }
export const RECORDING_MS = 5000

export type AccessUnit = { bytes: Uint8Array; key: boolean }

export const readRecording = (): Uint8Array => readFileSync(new URL('./clip-960.h264', import.meta.url))

/**
 * One unit per picture. A new one starts at a delimiter, SPS or PPS that follows picture data, or at
 * a slice that is its picture's first.
 */
export function accessUnits(bytes: Uint8Array): AccessUnit[] {
  const units: AccessUnit[] = []
  let start = 0
  let hasPicture = false
  let key = false
  for (let i = 0; i + 3 < bytes.length; i++) {
    if (bytes[i] !== 0 || bytes[i + 1] !== 0 || bytes[i + 2] !== 1) continue
    const type = bytes[i + 3]! & 0x1f
    const slice = type === 1 || type === 5
    // `first_mb_in_slice` leads the slice header, and its value 0 is written as a single 1 bit.
    const firstSlice = slice && (bytes[i + 4]! & 0x80) !== 0
    if (hasPicture && (firstSlice || type === 7 || type === 8 || type === 9)) {
      const cut = bytes[i - 1] === 0 ? i - 1 : i // a 4-byte start code belongs to the new unit
      units.push({ bytes: bytes.subarray(start, cut), key })
      start = cut
      hasPicture = false
      key = false
    }
    hasPicture ||= slice
    key ||= type === 5 // an IDR slice
    i += 2
  }
  if (start < bytes.length) units.push({ bytes: bytes.subarray(start), key })
  return units
}

function base64(bytes: Uint8Array): string {
  let binary = ''
  // In pieces: a whole picture is too many arguments for one call.
  for (let at = 0; at < bytes.length; at += 0x8000) binary += String.fromCharCode(...bytes.subarray(at, at + 0x8000))
  return btoa(binary)
}

/** One base64 access unit per picture, as a frame carries it. */
export const framesOf = (bytes: Uint8Array): { data: string; key: boolean }[] =>
  accessUnits(bytes).map((unit) => ({ data: base64(unit.bytes), key: unit.key }))

export const recordedFrames = (): { data: string; key: boolean }[] => framesOf(readRecording())
