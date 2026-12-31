// Daemon frame records -> contract Frames: seq on posted frames only, base64, key-frame recovery.

import type { Frame } from '../../protocol.ts'
import type { Posts } from '../posts.ts'
import type { FrameRecord } from './records.ts'

export type FrameSender = {
  send(record: FrameRecord): void
  seq(): number
}

export function createFrameSender(options: {
  viewerId: string
  panel: string
  startSeq: number
  posts: Posts
  askKey: () => void
}): FrameSender {
  let seq = options.startSeq
  let dropping = false

  function send(record: FrameRecord): void {
    if (record.codec === 'h264' && dropping) {
      if (!record.key) {
        options.askKey()
        return
      }
      dropping = false
    }
    const frame: Frame = {
      viewerId: options.viewerId,
      epoch: record.epoch,
      seq: seq + 1,
      codec: record.codec,
      key: record.key,
      width: record.width,
      height: record.height,
      timestampUs: record.timestampUs,
      data: Buffer.from(record.payload).toString('base64')
    }
    if (options.posts.frame(frame, options.panel)) {
      seq += 1
      return
    }
    if (record.codec === 'h264') {
      dropping = true
      options.askKey()
    }
  }

  return { send, seq: () => seq }
}
