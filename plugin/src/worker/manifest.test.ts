import { assert, test } from 'orca/testing'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import { WORKER_VERSION } from './sidecar/supervisor.ts'

const text = (relative: string): string =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8')

test('the worker version is the manifest version and the Cargo workspace version', () => {
  const manifest = JSON.parse(text('../../orca-plugin.json')) as { version?: string }
  const cargo = text('../../../Cargo.toml')
  const block = cargo.match(/\[workspace\.package\][\s\S]*?\n(?:\[|$)/)?.[0] ?? ''
  const version = block.match(/^version\s*=\s*"([^"]+)"/m)?.[1]
  assert.equal(WORKER_VERSION, manifest.version)
  assert.equal(WORKER_VERSION, version)
})
