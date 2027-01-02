// A real loopback HTTP server that speaks the daemon's operator API for worker tests.

import { createServer, type IncomingMessage, type ServerResponse, type Server, type ServerSocket } from 'node:http'
import type { DaemonSnapshot } from '../state/map.ts'
import { FakeViewerHub, type FakeStreamPlan, type FakeViewerStream } from './fake-viewer.ts'
import { agentLease, daemonSnapshot, humanLease } from './wire.ts'

export const FAKE_OPERATOR_TOKEN = 'operator-token-OP-SECRET-7d1c'

export type FakeRequest = {
  method: string
  url: string
  path: string
  query: Record<string, string>
  headers: Record<string, string | string[] | undefined>
  rawBody: string
  body: unknown
}

export type FakeReply =
  | { json: unknown; status?: number }
  | { raw: string; status?: number; contentType?: string }
  | { hangUp: true }
  | { stream: FakeStreamPlan }

export type FakeDaemon = {
  readonly port: number
  readonly token: string
  readonly requests: FakeRequest[]
  readonly viewers: FakeViewerStream[]
  snapshot(): DaemonSnapshot
  version(): number
  update(partial: Partial<DaemonSnapshot>): void
  bump(): void
  setToken(token: string): void
  override: ((request: FakeRequest) => FakeReply | undefined | Promise<FakeReply | undefined>) | null
  close(): Promise<void>
}

type Waiter = { res: ServerResponse }

const parseQuery = (text: string): Record<string, string> => {
  const query: Record<string, string> = {}
  if (!text) return query
  for (const pair of text.split('&')) {
    const at = pair.indexOf('=')
    if (at < 0) continue
    query[pair.slice(0, at)] = pair.slice(at + 1)
  }
  return query
}

export async function createFakeDaemon(
  options: { token?: string; snapshot?: DaemonSnapshot } = {}
): Promise<FakeDaemon> {
  let token = options.token ?? FAKE_OPERATOR_TOKEN
  let state: DaemonSnapshot = options.snapshot ?? daemonSnapshot()
  let version = 1
  const requests: FakeRequest[] = []
  const waiters: Waiter[] = []
  const sockets = new Set<ServerSocket>()
  const viewerHub = new FakeViewerHub()

  const send = (res: ServerResponse, reply: FakeReply): void => {
    if (res.destroyed) return
    if ('hangUp' in reply) {
      res.destroy()
      return
    }
    if ('raw' in reply) {
      res.writeHead(reply.status ?? 200, { 'content-type': reply.contentType ?? 'application/json' })
      res.end(reply.raw)
      return
    }
    if (!('json' in reply)) return
    res.writeHead(reply.status ?? 200, { 'content-type': 'application/json' })
    res.end(JSON.stringify(reply.json))
  }

  const deliver = (res: ServerResponse, reply: FakeReply): void => {
    if ('stream' in reply) viewerHub.open(res, reply.stream)
    else send(res, reply)
  }

  const snapshotReply = (): FakeReply => ({ json: { version, snapshot: state } })
  const flushWaiters = (): void => {
    const all = waiters.splice(0)
    for (const waiter of all) send(waiter.res, snapshotReply())
  }

  let server: Server
  const handler = (req: IncomingMessage, res: ServerResponse): void => {
    res.on('error', () => {})
    req.on('error', () => {})
    const rawUrl = req.url ?? '/'
    const at = rawUrl.indexOf('?')
    const path = at >= 0 ? rawUrl.slice(0, at) : rawUrl
    const query = parseQuery(at >= 0 ? rawUrl.slice(at + 1) : '')
    let rawBody = ''
    req.setEncoding('utf8')
    req.on('data', (chunk: string) => {
      rawBody += String(chunk)
    })
    req.on('end', () => {
      let body: unknown = undefined
      if (rawBody.length > 0) {
        try {
          body = JSON.parse(rawBody)
        } catch {
          body = undefined
        }
      }
      const request: FakeRequest = {
        method: (req.method ?? 'GET').toUpperCase(),
        url: rawUrl,
        path,
        query,
        headers: req.headers,
        rawBody,
        body
      }
      requests.push(request)
      if (res.destroyed) return
      const host = req.headers.host
      if (host !== `127.0.0.1:${port}` || req.headers.origin !== undefined) {
        send(res, { status: 403, json: { error: { code: 'forbidden', message: 'Forbidden.' } } })
        return
      }
      if (req.headers.authorization !== `Bearer ${token}`) {
        send(res, { status: 401, json: { error: { code: 'unauthorized', message: 'Unauthorized.' } } })
        return
      }
      const overridden = daemon.override?.(request)
      if (overridden && typeof (overridden as Promise<FakeReply | undefined>).then === 'function') {
        void (overridden as Promise<FakeReply | undefined>).then((reply) => {
          if (reply) deliver(res, reply)
        })
        return
      }
      if (overridden) {
        deliver(res, overridden as FakeReply)
        return
      }
      if (request.method === 'GET' && path === '/v1/operator/snapshot') {
        const after = query.after === undefined ? undefined : Number(query.after)
        const waitMs = query.waitMs === undefined ? 0 : Number(query.waitMs)
        if (query.after !== undefined && !Number.isInteger(after)) {
          send(res, { status: 400, json: { error: { code: 'invalid_input', message: 'The request is not valid.' } } })
          return
        }
        if (after !== undefined && after === version && waitMs > 0) {
          waiters.push({ res })
          return
        }
        send(res, snapshotReply())
        return
      }
      if (request.method === 'POST' && path === '/v1/operator/spaces') {
        send(res, { json: { spaceId: 'space-created' } })
        return
      }
      const tokenRoute = path.match(/^\/v1\/operator\/spaces\/([^/]+)\/token$/)
      if (request.method === 'PUT' && tokenRoute) return send(res, { json: {} })
      const run = path.match(/^\/v1\/operator\/spaces\/([^/]+)\/run$/)
      if (request.method === 'POST' && run) return send(res, { json: {} })
      const take = path.match(/^\/v1\/operator\/spaces\/([^/]+)\/take$/)
      if (request.method === 'POST' && take) {
        const id = decodeURIComponent(take[1]!)
        const space = state.spaces.find((candidate) => candidate.id === id)
        send(res, { json: { lease: space?.lease ?? humanLease(), saved: false } })
        return
      }
      const handBack = path.match(/^\/v1\/operator\/spaces\/([^/]+)\/hand-back$/)
      if (request.method === 'POST' && handBack) return send(res, { json: { lease: agentLease() } })
      const clipboard = path.match(/^\/v1\/operator\/spaces\/([^/]+)\/clipboard\/(send|fetch)$/)
      if (request.method === 'POST' && clipboard) return send(res, { json: { bytes: 0 } })
      const logs = path.match(/^\/v1\/operator\/spaces\/([^/]+)\/logs$/)
      if (request.method === 'GET' && logs) return send(res, { json: { lines: [], truncated: false } })
      if (request.method === 'POST' && /^\/v1\/operator\/spaces\/[^/]+\/project\/run$/.test(path)) return send(res, { json: {} })
      if (request.method === 'GET' && /^\/v1\/operator\/spaces\/[^/]+\/project\/output$/.test(path)) return send(res, { json: { lines: [], truncated: false } })
      if (request.method === 'PUT' && /^\/v1\/operator\/spaces\/[^/]+\/port$/.test(path)) return send(res, { json: {} })
      const external = path.match(/^\/v1\/operator\/spaces\/([^/]+)\/external$/)
      if (request.method === 'POST' && external) {
        return send(res, {
          json: {
            url: `http://127.0.0.1:${port}/x/${'0'.repeat(64)}`,
            expiresAt: 1_060_000
          }
        })
      }
      const orphan = path.match(/^\/v1\/operator\/orphans\/([^/]+)\/run$/)
      if (request.method === 'POST' && orphan) return send(res, { json: { spaceId: null } })
      if (request.method === 'POST' && path === '/v1/operator/workspaces/sync') {
        return send(res, { json: { removed: [] } })
      }
      if (request.method === 'POST' && path === '/v1/operator/workspaces/removed') {
        return send(res, { json: { spaceId: null } })
      }
      if (request.method === 'PUT' && path === '/v1/operator/settings') return send(res, { json: {} })
      if (request.method === 'POST' && /^\/v1\/operator\/spaces\/[^/]+\/viewer$/.test(path)) {
        return void viewerHub.open(res, { opened: 'auto' })
      }
      const viewerRoute = path.match(/^\/v1\/operator\/viewers\/([^/]+)\/(profile|key|input)$/)
      if (request.method === 'POST' && viewerRoute) {
        if (!viewerHub.known(decodeURIComponent(viewerRoute[1]!))) {
          return send(res, { status: 404, json: { error: { code: 'viewer_gone', message: 'The picture was closed.' } } })
        }
        return send(res, { json: {} })
      }
      send(res, { status: 404, json: {} })
    })
  }

  server = createServer(handler)
  server.on('connection', (socket: ServerSocket) => {
    sockets.add(socket)
    socket.on('close', () => sockets.delete(socket))
  })
  await new Promise<void>((resolve) => server.listen(0, '127.0.0.1', resolve))
  const address = server.address()
  const port = typeof address === 'object' && address ? address.port : 0

  const daemon: FakeDaemon = {
    port,
    token,
    requests,
    viewers: viewerHub.streams,
    snapshot: () => state,
    version: () => version,
    update(partial) {
      state = { ...state, ...partial }
      version += 1
      flushWaiters()
    },
    bump() {
      version += 1
      flushWaiters()
    },
    setToken(next) {
      token = next
    },
    override: null,
    async close() {
      for (const waiter of waiters.splice(0)) {
        if (!waiter.res.destroyed) waiter.res.destroy()
      }
      for (const socket of sockets) {
        try {
          socket.destroy()
        } catch {
          // already closed
        }
      }
      sockets.clear()
      server.closeAllConnections?.()
      await new Promise<void>((resolve) => {
        server.close(() => resolve())
      })
    }
  }
  return daemon
}
