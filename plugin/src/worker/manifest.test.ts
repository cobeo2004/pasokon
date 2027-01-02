import { assert, test } from 'orca/testing'
import { readFileSync } from 'node:fs'
import { fileURLToPath } from 'node:url'
import {
  DEFAULT_MCP_MODE,
  DEFAULT_SYNC_MAX_FILES,
  DEFAULT_SYNC_MAX_MEGABYTES,
  MAX_SYNC_MAX_FILES,
  MAX_SYNC_MAX_MEGABYTES,
  MCP_MODES,
  normalizeMcpMode
} from './settings.ts'
import { WORKER_VERSION } from './sidecar/supervisor.ts'

const text = (relative: string): string =>
  readFileSync(fileURLToPath(new URL(relative, import.meta.url)), 'utf8')

type Manifest = {
  version?: string
  engines?: Record<string, string>
  capabilities?: { kind: string }[]
  contributes?: {
    mcpServers?: { name?: string; command?: string; args?: string[]; env?: unknown }[]
    settings?: {
      key?: string
      title?: string
      description?: string
      type?: string
      default?: unknown
      minimum?: number
      maximum?: number
      enum?: unknown
      enumLabels?: unknown
    }[]
  }
}

const manifest = (): Manifest => JSON.parse(text('../../orca-plugin.json')) as Manifest

test('the worker version is the manifest version and the Cargo workspace version', () => {
  const parsed = manifest()
  const cargo = text('../../../Cargo.toml')
  const block = cargo.match(/\[workspace\.package\][\s\S]*?\n(?:\[|$)/)?.[0] ?? ''
  const version = block.match(/^version\s*=\s*"([^"]+)"/m)?.[1]
  assert.equal(WORKER_VERSION, parsed.version)
  assert.equal(WORKER_VERSION, version)
})

test('the manifest offers the pasokon MCP server with no env, path or mode', () => {
  assert.deepEqual(manifest().contributes?.mcpServers, [
    { name: 'pasokon', command: 'pasokon', args: ['mcp'] }
  ])
})

test('the mcpMode setting uses the words the worker accepts', () => {
  const setting = (manifest().contributes?.settings ?? []).find(
    (entry) => entry.key === 'mcpMode'
  )
  assert.ok(setting)
  assert.equal(setting.title, 'Tools for agents')
  assert.equal(
    setting.description,
    'How agents see pasokon. Agents you start afterwards use the new choice.'
  )
  assert.equal(setting.type, 'string')
  assert.equal(setting.default, DEFAULT_MCP_MODE)
  assert.deepEqual(setting.enum, [...MCP_MODES])
  assert.deepEqual(setting.enumLabels, [
    'Search and scripts (fewer tokens)',
    'Every tool by itself'
  ])
  for (const word of MCP_MODES) assert.equal(normalizeMcpMode(word), word)
  assert.equal(normalizeMcpMode('other'), DEFAULT_MCP_MODE)
})

test('the capabilities are the same five and the engine stays the same', () => {
  const parsed = manifest()
  assert.deepEqual(parsed.capabilities, [
    { kind: 'workspace:read' },
    { kind: 'workspace:write' },
    { kind: 'notifications:show' },
    { kind: 'settings:own' },
    { kind: 'secrets:own' }
  ])
  assert.deepEqual(parsed.engines, { orca: '>=1.4.291' })
})

test('the manifest offers the two project copy limits the worker accepts', () => {
  const settings = manifest().contributes?.settings ?? []
  const megabytes = settings.find((entry) => entry.key === 'syncMaxMegabytes')
  assert.ok(megabytes)
  assert.equal(megabytes.title, 'Largest project to copy (MB)')
  assert.equal(
    megabytes.description,
    "A bigger project is not copied. Secret files, .git and ignored files don't count."
  )
  assert.equal(megabytes.type, 'integer')
  assert.equal(megabytes.default, DEFAULT_SYNC_MAX_MEGABYTES)
  assert.equal(megabytes.minimum, 1)
  assert.equal(megabytes.maximum, MAX_SYNC_MAX_MEGABYTES)

  const files = settings.find((entry) => entry.key === 'syncMaxFiles')
  assert.ok(files)
  assert.equal(files.title, 'Most files to copy')
  assert.equal(files.description, 'A project with more files is not copied.')
  assert.equal(files.type, 'integer')
  assert.equal(files.default, DEFAULT_SYNC_MAX_FILES)
  assert.equal(files.minimum, 1)
  assert.equal(files.maximum, MAX_SYNC_MAX_FILES)
})
