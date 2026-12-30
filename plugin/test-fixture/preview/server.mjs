// Serves the plugin folder to the preview's pages.

import { readFile } from 'node:fs/promises'
import { createServer } from 'node:http'
import { stripTypeScriptTypes } from 'node:module'
import { dirname, extname, resolve, sep } from 'node:path'
import { fileURLToPath } from 'node:url'
import { themed } from './theme.mjs'

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), '../..')
const TYPES = { '.html': 'text/html', '.ts': 'text/javascript', '.js': 'text/javascript', '.css': 'text/css' }

/** The plugin folder on 127.0.0.1, with the types stripped as Orca strips them. */
export async function serve() {
  const server = createServer(async (request, response) => {
    let url, path
    try {
      url = new URL(request.url, 'http://preview')
      path = decodeURIComponent(url.pathname)
    } catch {
      return void response.writeHead(400).end()
    }
    if (path === '/favicon.ico') return void response.writeHead(204).end()
    const file = resolve(ROOT, `.${path}`)
    const type = TYPES[extname(file)]
    if (!type || !file.startsWith(ROOT + sep)) return void response.writeHead(404).end()
    try {
      let body = await readFile(file, 'utf8')
      if (file.endsWith('.ts')) body = stripTypeScriptTypes(body)
      if (file.endsWith('.html')) body = themed(body, url.searchParams.get('theme') === 'dark' ? 'dark' : 'light')
      response.writeHead(200, { 'content-type': `${type}; charset=utf-8`, 'cache-control': 'no-store' }).end(body)
    } catch {
      response.writeHead(404).end()
    }
  })
  await new Promise((ready) => server.listen(0, '127.0.0.1', ready))
  return server
}
