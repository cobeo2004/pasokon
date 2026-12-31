// Takes a list of shots, a few pages at once.

import { setTimeout as sleep } from 'node:timers/promises'
import { launch } from './launch.mjs'

const AT_ONCE = 3

async function shoot(preview, shot) {
  let page
  try {
    page = await preview.open(shot)
    await sleep(shot.wait ?? 700)
    for (const step of shot.act ?? []) await page.act(step)
    // Nothing waits where the picture is of something on its way out.
    await sleep(shot.settle ?? 250)
    if (shot.out) await page.screenshot(shot.out)
    return { out: shot.out, calls: await page.calls(), errors: page.errors, threw: page.threw }
  } catch (error) {
    return { out: shot.out, failed: error.message, errors: page?.errors ?? [], threw: page?.threw ?? false }
  } finally {
    await page?.close()
  }
}

/** Takes every shot and closes what it started, also when the run is interrupted. */
export async function takeShots(shots) {
  const starting = launch()
  // Listening before Chrome is up, or a stop while it starts leaves it and its profile behind.
  const stop = () => void starting.then((preview) => preview.close()).finally(() => process.exit(130))
  process.once('SIGINT', stop)
  process.once('SIGTERM', stop)
  const preview = await starting
  const results = []
  try {
    let next = 0
    const lane = async () => {
      for (let i = next++; i < shots.length; i = next++) results[i] = await shoot(preview, shots[i])
    }
    await Promise.all(Array.from({ length: Math.min(AT_ONCE, shots.length) }, lane))
  } finally {
    await preview.close()
  }
  return results
}
