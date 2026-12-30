// The WebCodecs codec string of an H.264 Annex B key frame: "avc1." then the profile, constraint and
// level bytes that follow the SPS header (RFC 6381).

const SPS = 7

export function codecString(accessUnit: Uint8Array): string | null {
  // A 4-byte start code is a zero before a 3-byte one, so looking for 00 00 01 finds both.
  for (let i = 0; i + 6 < accessUnit.length; i++) {
    if (accessUnit[i] !== 0 || accessUnit[i + 1] !== 0 || accessUnit[i + 2] !== 1) continue
    if ((accessUnit[i + 3]! & 0x1f) !== SPS) continue
    const named = [accessUnit[i + 4]!, accessUnit[i + 5]!, accessUnit[i + 6]!]
    return `avc1.${named.map((byte) => byte.toString(16).padStart(2, '0')).join('').toUpperCase()}`
  }
  return null
}
