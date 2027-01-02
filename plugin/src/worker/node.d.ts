// Only the Node pieces the worker and its tests use. Orca's types carry no Node typings, and
// nothing is installed. The test-fixture also declares the URL form of readFileSync.

declare var process: {
  env: Record<string, string | undefined>
  execPath: string
  platform: string
  cwd(): string
  on(event: string, listener: (...args: any[]) => void): void
}

declare function setImmediate(callback: (...args: any[]) => void): unknown

declare var Buffer: {
  from(bytes: Uint8Array): Uint8Array & { toString(encoding: 'base64'): string }
  from(text: string, encoding: 'utf8' | 'hex'): Uint8Array
}

declare module 'node:crypto' {
  export function randomBytes(size: number): { toString(encoding: 'hex'): string }
  export function timingSafeEqual(a: Uint8Array, b: Uint8Array): boolean
}

declare module 'node:fs' {
  export type Stats = {
    dev: number
    ino: number
    size: number
    mtimeMs: number
    isFile(): boolean
    isDirectory(): boolean
    isSymbolicLink(): boolean
  }
  export function readFileSync(path: URL): Uint8Array<ArrayBuffer>
  export function readFileSync(path: string, encoding: 'utf8'): string
  export function writeFileSync(path: string, data: string, options?: { encoding?: string }): void
  export function lstatSync(path: string): Stats
  export function statSync(path: string): Stats
  export function accessSync(path: string, mode?: number): void
  export function mkdirSync(path: string, options?: { recursive?: boolean }): string | undefined
  export function symlinkSync(target: string, path: string): void
  export function existsSync(path: string): boolean
  export function mkdtempSync(prefix: string): string
  export function rmSync(path: string, options?: { recursive?: boolean; force?: boolean }): void
  export const constants: { F_OK: number; X_OK: number }
}

declare module 'node:child_process' {
  export type NodeWritable = {
    on(event: string, listener: (...args: any[]) => void): void
    write(chunk: string): boolean
    end(): void
  }
  export type NodeReadable = {
    on(event: string, listener: (...args: any[]) => void): void
    setEncoding(encoding: string): void
  }
  export type NodeChild = {
    stdin: NodeWritable | null
    stdout: NodeReadable | null
    stderr: NodeReadable | null
    pid?: number
    kill(signal?: string): boolean
    on(event: string, listener: (...args: any[]) => void): void
  }
  export function spawn(
    command: string,
    args: string[],
    options?: { stdio?: 'pipe'; shell?: boolean; env?: Record<string, string | undefined> }
  ): NodeChild
}

declare module 'node:http' {
  export type IncomingMessage = {
    method?: string
    url?: string
    statusCode?: number
    headers: Record<string, string | string[] | undefined>
    setEncoding(encoding: string): void
    destroy(): void
    on(event: string, listener: (...args: any[]) => void): void
  }
  export type ServerResponse = {
    statusCode?: number
    destroyed?: boolean
    setHeader(name: string, value: string): void
    writeHead(status: number, headers?: Record<string, string>): void
    write(chunk: Uint8Array | string): void
    end(body?: string): void
    destroy(): void
    on(event: string, listener: (...args: any[]) => void): void
  }
  export type ClientRequest = {
    on(event: string, listener: (...args: any[]) => void): void
    write(chunk: string): void
    end(): void
    destroy(): void
  }
  export type Server = {
    listen(port: number, host: string, callback?: () => void): void
    address(): { port: number } | string | null
    close(callback?: () => void): void
    closeAllConnections?(): void
    on(event: string, listener: (...args: any[]) => void): void
  }
  export type ServerSocket = {
    destroy(): void
    on(event: string, listener: (...args: any[]) => void): void
  }
  export function createServer(handler: (req: IncomingMessage, res: ServerResponse) => void): Server
  export function request(
    options: {
      host: string
      port: number
      path: string
      method: string
      headers: Record<string, string>
      agent?: boolean
    },
    callback?: (res: IncomingMessage) => void
  ): ClientRequest
}

declare module 'node:os' {
  export function homedir(): string
  export function tmpdir(): string
}

declare module 'node:path' {
  export function join(...parts: string[]): string
  export function dirname(path: string): string
  export function resolve(...parts: string[]): string
}

declare module 'node:url' {
  export function fileURLToPath(url: URL): string
}
