// Every item of the tab's three menus, in each status and lease, with and without what `can` allows.

import { assert, test } from 'orca/testing'
import type { SpaceStatus } from '../../../protocol.ts'
import { agentLease, askingLease, humanLease, space } from '../../testing/snapshots.ts'
import { moreItems } from '../../view/space/more-model.ts'
import { clipboardItems } from './clipboard-model.ts'
import { sendKeyItems } from './send-keys-model.ts'

const OFF = 'It is not running'
const EXTERNAL = 'Open External Viewer'

/** What More shows with everything allowed, as `label` or `label: why it cannot run`. */
const MORE: [SpaceStatus, string[]][] = [
  [{ kind: 'running' }, [EXTERNAL, 'Restart', 'Suspend', 'Stop…', 'Reset…']],
  [{ kind: 'suspended', why: 'idle' }, [`${EXTERNAL}: ${OFF}`, `Restart: ${OFF}`, 'Resume', 'Stop…', 'Reset…']],
  [{ kind: 'suspended', why: 'person' }, [`${EXTERNAL}: ${OFF}`, `Restart: ${OFF}`, 'Resume', 'Stop…', 'Reset…']],
  [{ kind: 'stopped' }, [`${EXTERNAL}: ${OFF}`, `Restart: ${OFF}`, `Suspend: ${OFF}`, `Stop…: ${OFF}`, 'Reset…']],
  [{ kind: 'failed', message: 'x' }, [`${EXTERNAL}: ${OFF}`, 'Restart', `Suspend: ${OFF}`, `Stop…: ${OFF}`, 'Reset…']],
  [{ kind: 'busy', op: 'starting' }, [EXTERNAL, 'Restart', 'Suspend', 'Stop…', 'Reset…'].map((label) => `${label}: Starting…`)]
]
const LEASES = [agentLease(), askingLease(), humanLease()]
const ALL = { teleport: true, clipboard: true, externalViewer: true, reset: true, suspend: true }
const NONE = { teleport: false, clipboard: false, externalViewer: false, reset: false, suspend: false }

const read = (items: { label: string; disabled?: string | null }[]) =>
  items.map(({ label, disabled }) => (disabled ? `${label}: ${disabled}` : label))

test('each status and lease, with everything allowed and with nothing', () => {
  for (const [status, more] of MORE) {
    for (const lease of LEASES) {
      for (const can of [ALL, NONE]) {
        const on = space('app', { status, lease, can })
        const what = `${status.kind} ${lease.owner} ${can === ALL ? 'all' : 'none'}`
        // As the surface has it with a live picture and contact.
        const controlling = status.kind === 'running' && lease.owner === 'human'
        const reason = lease.owner === 'human' ? "The picture isn't live here" : 'Take control first'
        const why = (label: string) => (controlling ? label : `${label}: ${reason}`)

        assert.deepEqual(
          read(clipboardItems(on, { controlling, handing: false, lost: false, ready: true, working: false })),
          can.clipboard ? ['Send my clipboard to this computer', "Copy this computer's clipboard to my Mac"].map(why) : [],
          what
        )
        assert.deepEqual(
          read(sendKeyItems(on, { controlling, handing: false, lost: false, ready: true })),
          ['Ctrl+W', 'Ctrl+T', 'Ctrl+N', 'Ctrl+Q', 'Alt+Tab', 'Super', 'Print Screen'].map(why),
          what
        )
        const allowed = can === ALL ? more : more.filter((line) => !/^(Open External|Suspend|Reset)/.test(line))
        assert.deepEqual(read(moreItems(on, { kind: 'ready' }, { remove: false })), allowed, what)
      }
    }
  }
})

test('while contact is lost, nothing in any of the three can be chosen', () => {
  const on = space('app', { lease: humanLease() })
  const items = [
    ...clipboardItems(on, { controlling: false, handing: false, lost: true, ready: true, working: false }),
    ...sendKeyItems(on, { controlling: false, handing: false, lost: true, ready: true }),
    ...moreItems(on, { kind: 'ready' }, { remove: false, lost: true })
  ]
  assert.deepEqual([...new Set(items.map((item) => item.disabled))], ['Lost contact'])
})

test('while pasokon is not ready, Clipboard and Send keys say so, whoever has control', () => {
  const on = space('app', { lease: humanLease() })
  const items = [
    ...clipboardItems(on, { controlling: false, handing: false, lost: false, ready: false, working: false }),
    ...sendKeyItems(on, { controlling: false, handing: false, lost: false, ready: false })
  ]
  assert.deepEqual([...new Set(items.map((item) => item.disabled))], ["pasokon isn't ready"])
})
