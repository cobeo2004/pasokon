// A small Node script that stands in for the pasokon daemon child in process tests.
// Configuration comes from FAKE_CHILD_* environment variables.

import http from 'node:http'
import crypto from 'node:crypto'

const mode = process.env.FAKE_CHILD_MODE ?? 'ready'
let firstLineSeen = false
let server = null
let stdinEnded = false

function makeServer() {
  return http.createServer((_req, res) => {
    res.writeHead(404, { 'content-type': 'application/json' })
    res.end('{}')
  })
}

function emitReady(overrides = {}) {
  server = makeServer()
  server.listen(0, '127.0.0.1', () => {
    const port = server.address().port
    const token = crypto.randomBytes(16).toString('hex')
    const line = {
      ready: true,
      port,
      operatorToken: token,
      version: process.env.FAKE_CHILD_VERSION ?? '0.1.0',
      protocol: process.env.FAKE_CHILD_PROTOCOL ? Number(process.env.FAKE_CHILD_PROTOCOL) : 1,
      ...overrides
    }
    process.stdout.write(`${JSON.stringify(line)}\n`)
    if (mode === 'ready-then-exit') {
      setTimeout(() => {
        server.close()
        process.exit(0)
      }, 0)
    }
    if (stdinEnded) shutdown()
  })
}

function shutdown() {
  if (server) {
    const current = server
    server = null
    current.close()
  }
  process.exit(0)
}

async function floodStderr() {
  const line = `${'z'.repeat(99)}\n`
  for (let i = 0; i < 10_486; i++) {
    const ok = process.stderr.write(line)
    if (!ok) await new Promise((resolve) => process.stderr.once('drain', resolve))
  }
}

async function onFirstLine() {
  if (firstLineSeen) return
  firstLineSeen = true
  if (mode === 'ready') {
    emitReady()
  } else if (mode === 'wrong-protocol') {
    emitReady({ protocol: 2 })
  } else if (mode === 'wrong-version') {
    emitReady({ version: '9.9.9' })
  } else if (mode === 'stderr-flood') {
    await floodStderr()
    emitReady()
  } else if (mode === 'ready-false') {
    process.stdout.write(
      `${JSON.stringify({
        ready: false,
        error: {
          code: 'backend_failed',
          message: process.env.FAKE_CHILD_MESSAGE ?? 'Another pasokon service is already running.'
        }
      })}\n`
    )
    process.exit(1)
  } else if (mode === 'silent') {
    // stay alive until stdin closes
  } else if (mode === 'half') {
    process.stdout.write('{"ready":true,"port":1234')
  } else if (mode === 'half-exit') {
    process.stdout.write('{"ready":true')
    process.exit(0)
  } else if (mode === 'ready-then-exit') {
    emitReady()
  } else {
    emitReady()
  }
}

process.stdin.setEncoding('utf8')
let input = ''
process.stdin.on('data', (chunk) => {
  input += chunk
  if (input.includes('\n')) void onFirstLine()
})
process.stdin.on('end', () => {
  stdinEnded = true
  if (!firstLineSeen) process.exit(0)
  shutdown()
})
process.stdin.resume()
