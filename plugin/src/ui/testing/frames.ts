import type { Frame } from '../../protocol.ts'

export function frame(seq: number, over: Partial<Frame> = {}): Frame {
  return {
    viewerId: 'v1',
    epoch: 1,
    seq,
    codec: 'h264',
    key: false,
    width: 1280,
    height: 800,
    timestampUs: seq * 1000,
    data: '',
    ...over
  }
}
