// Stand-ins for the browser's decoder, pictures and canvas, driven by hand from a test.

export function picture(width = 1280, height = 800) {
  return {
    displayWidth: width,
    displayHeight: height,
    width,
    height,
    closes: 0,
    close() {
      this.closes++
    }
  }
}
export type Picture = ReturnType<typeof picture>

export function fakeWebCodecs() {
  const decoders: FakeDecoder[] = []
  const pictures: Picture[] = []
  const drawn: unknown[] = []
  const frames: (() => void)[] = []
  const bitmaps: ((picture: Picture) => void)[] = []

  class FakeDecoder {
    static supported = true
    static async isConfigSupported(_config: { codec: string }) {
      return { supported: FakeDecoder.supported }
    }
    state = 'unconfigured'
    decodeQueueSize = 0
    config: Record<string, unknown> = {}
    chunks: { type: string; timestamp: number; data: Uint8Array }[] = []
    private readonly init: { output: (p: Picture) => void; error: (e: Error) => void }
    constructor(init: { output: (p: Picture) => void; error: (e: Error) => void }) {
      this.init = init
      decoders.push(this)
    }
    configure(config: Record<string, unknown>) {
      this.config = config
      this.state = 'configured'
    }
    decode(chunk: { type: string; timestamp: number; data: Uint8Array }) {
      if (this.state !== 'configured') throw new Error('not configured')
      this.chunks.push(chunk)
    }
    close() {
      if (this.state === 'closed') throw new Error('already closed')
      this.state = 'closed'
    }
    /** The decoder hands out one picture. */
    output(width?: number, height?: number): Picture {
      const made = picture(width, height)
      pictures.push(made)
      this.init.output(made)
      return made
    }
    /** As the browser does it: the decoder is closed, then told. */
    fail() {
      this.state = 'closed'
      this.init.error(new Error('decoder failed'))
    }
  }

  const canvas = {
    width: 0,
    height: 0,
    contextOptions: null as unknown,
    getContext(_kind: '2d', options: { alpha: false }) {
      canvas.contextOptions = options
      return { drawImage: (image: unknown) => void drawn.push(image) }
    }
  }

  return {
    FakeDecoder,
    canvas,
    decoders,
    pictures,
    drawn,
    EncodedVideoChunk: class {
      constructor(init: object) {
        Object.assign(this, init)
      }
    },
    createImageBitmap: (_blob: Blob) => new Promise<Picture>((resolve) => bitmaps.push(resolve)),
    /** Finishes the JPEG decode that was asked for `index`th, counting from the oldest unfinished. */
    bitmap(index = 0): Picture {
      const made = picture()
      pictures.push(made)
      bitmaps.splice(index, 1)[0]!(made)
      return made
    },
    requestAnimationFrame: (run: () => void) => frames.push(run),
    /** Runs the animation frame callbacks that are waiting. */
    paint() {
      for (const run of frames.splice(0)) run()
    },
    unclosed: () => pictures.filter((p) => p.closes === 0),
    closedTwice: () => pictures.filter((p) => p.closes > 1)
  }
}
