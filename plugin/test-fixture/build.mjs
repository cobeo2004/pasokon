// Writes test-fixture/.build, a plugin of its own: the shared UI with the fixture's worker and pages.
// It never ships. Run: node plugin/test-fixture/build.mjs

import { cpSync, mkdirSync, readdirSync, rmSync } from 'node:fs'
import { dirname, join } from 'node:path'
import { fileURLToPath } from 'node:url'

const fixture = dirname(fileURLToPath(import.meta.url))
const plugin = dirname(fixture)
const out = join(fixture, '.build')

rmSync(out, { recursive: true, force: true })
mkdirSync(join(out, 'test-fixture'), { recursive: true })
// Only the contract and the UI: the fixture has its own worker.
cpSync(join(plugin, 'src/protocol.ts'), join(out, 'src/protocol.ts'))
cpSync(join(plugin, 'src/ui'), join(out, 'src/ui'), { recursive: true })
for (const name of readdirSync(fixture)) {
  if (/\.(ts|html|h264)$/.test(name)) cpSync(join(fixture, name), join(out, 'test-fixture', name))
}
cpSync(join(fixture, 'manifest.json'), join(out, 'orca-plugin.json'))
console.log(out)
