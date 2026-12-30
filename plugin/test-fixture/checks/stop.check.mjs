// The preview's tools when they are stopped: nothing of theirs may stay.

import assert from 'node:assert/strict'
import { execFileSync, spawn } from 'node:child_process'
import { mkdtemp, readdir, rm } from 'node:fs/promises'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { setTimeout as sleep } from 'node:timers/promises'
import { fileURLToPath } from 'node:url'
import { check, until } from './harness.mjs'

/** The processes that name `folder`: those of the run under test and nobody else's. */
const naming = (folder) =>
  execFileSync('ps', ['-axww', '-o', 'pid=,command='], { encoding: 'utf8' })
    .split('\n')
    .filter((line) => line.includes(folder))
    .map((line) => parseInt(line, 10))

check('shots stopped while Chrome starts leave no Chrome and no profile', {}, async () => {
  const tmp = await mkdtemp(join(tmpdir(), 'pk-stop-'))
  const profiles = async () => (await readdir(tmp)).filter((name) => name.startsWith('pasokon-preview-'))
  const tool = fileURLToPath(new URL('../preview/take-shots.mjs', import.meta.url))
  const env = { ...process.env, TMPDIR: tmp }
  const run = spawn(process.execPath, [tool, join(tmp, 'shots'), 'lease-asks'], { env, stdio: 'ignore' })
  const ended = new Promise((done) => run.once('exit', done))
  try {
    // The profile is made just before Chrome is started, so this stop finds it starting.
    await until('the profile', async () => (await profiles()).length)
    run.kill('SIGTERM')
    await ended
    await sleep(500)
    assert.deepEqual({ profiles: await profiles(), processes: naming(tmp).length }, { profiles: [], processes: 0 })
  } finally {
    run.kill('SIGKILL')
    for (const pid of naming(tmp)) {
      try {
        process.kill(pid, 'SIGKILL')
      } catch {} // it went on its own
    }
    await rm(tmp, { recursive: true, force: true, maxRetries: 20, retryDelay: 100 })
  }
})
