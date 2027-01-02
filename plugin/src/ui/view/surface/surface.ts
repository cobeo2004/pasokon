// Wires one surface together: the store, the viewer client, the player, the input queue and the keys
// (ui-plan sections 3 to 5). The panel and the full tab build on what it returns.

import type { OrcaFrameApi } from 'orca/frame'
import type { Failure, Snapshot } from '../../../protocol.ts'
import type { Selection } from '../../core/state/selection.ts'
import { createStore } from '../../core/state/store.ts'
import { stopHeldKeys } from '../elements/held-keys.ts'
import { timerOn } from '../elements/timer.ts'
import { createAgentPosts } from './agent-posts.ts'
import { createBridge } from './bridge.ts'
import { createControl } from './control.ts'
import { BLANK, createFollow } from './follow.ts'
import { createIdleSetting } from './idle-setting.ts'
import { createInput } from './input.ts'
import { createPageKeyRequest } from './page-key.ts'
import { createPicture } from './picture.ts'
import { createSelectedSpace } from './selected-space.ts'
import { createSettling } from './settling.ts'
import { createVaultSecrets } from './vault-secrets.ts'

/** Which Space to show. `file` is the full tab's document: undefined until it arrives. */
export type Choose = (snapshot: Snapshot, selection: Selection, file: string | null | undefined) => Selection

export type Surface = ReturnType<typeof createSurface>

const USE_EVENTS = ['pointermove', 'pointerdown', 'keydown']

export function createSurface({
  kind,
  orca,
  document,
  choose,
  onStartRefused
}: {
  kind: 'panel' | 'tab'
  orca: OrcaFrameApi
  document: Document
  choose: Choose
  /** Offered why the start that came with taking control was refused. True: the caller shows it. */
  onStartRefused?: (spaceId: string, error: Failure) => boolean
}) {
  const view = document.defaultView!
  const now = () => view.performance.now()
  const setTimer = timerOn(view)
  const bridge = createBridge(orca, setTimer)
  const request = createPageKeyRequest(bridge)
  const vault = createVaultSecrets(bridge, () => Date.now(), (bytes) => void crypto.getRandomValues(bytes))

  const canvas = document.createElement('canvas')
  canvas.width = BLANK.width
  canvas.height = BLANK.height
  canvas.tabIndex = 0
  canvas.className = 'pk-canvas'

  const listeners = new Set<() => void>()
  const subscriptions: { dispose(): void }[] = []
  let boundLease = ''
  let wasLost = false
  let file: string | null | undefined
  let disposed = false
  const isDisposed = () => disposed

  function changed(): void {
    for (const listener of listeners) listener()
  }

  /** What a change of lease, viewer, contact or health does: to control first, then to input. */
  function bind(): void {
    const space = shown.space()
    const lease = space ? `${space.id}:${space.lease.owner}:${space.lease.epoch}` : ''
    if (lease !== boundLease) {
      boundLease = lease
      control.leaseMoved(space)
      input.leaseMoved(space?.guest ?? 'linux')
    }
    control.statusSeen(space)
    input.rebind(lease)
  }

  function update(): void {
    if (disposed) return
    // Before anything that draws, or what is about to be kept is taken away for a moment.
    if (store.snapshot) settling.seen(store.snapshot.health.state)
    follow.watch()
    bind()
    const back = wasLost && !store.lost
    wasLost = store.lost
    if (back) client.contactBack()
    changed()
  }

  const settling = createSettling({ setTimer, changed })
  const store = createStore({ request, now, setTimer, onChange: update })
  const shown = createSelectedSpace({ store, request, update, isDisposed })

  const { client, player } = createPicture({
    view, canvas, request, now, setTimer,
    surface: kind,
    followed: () => follow.followed,
    onState: () => {
      bind()
      changed()
    },
    onRev: (rev, sentAt) => store.noteRev(rev, sentAt),
    // Only a failed `state.get` says contact is lost, and once it is, the store's retries keep time.
    onUnanswered: () => {
      if (!store.lost) void store.refresh()
    }
  })

  const follow = createFollow({
    store, shown, client, canvas, now, update,
    choose: (next, selection) => choose(next, selection, file),
    askSpent: () => kind === 'panel' || file !== undefined
  })

  const handing = () => control.busy === 'handing'
  const input = createInput({ request, now, setTimer, store, client, shownSpace: shown.space, handing, bind, changed })
  const control = createControl({ request, store, shown, input, canvas, document, onStartRefused, changed, update, isDisposed })
  const idle = createIdleSetting(bridge, { changed, isDisposed })

  const seen = () => client.setVisible(document.visibilityState !== 'hidden')
  const used = () => client.activity()
  const agentPosts = createAgentPosts({ viewerId: () => client.viewerId, document, used })

  const allowHeldKeys = stopHeldKeys(document)

  function dispose(): void {
    if (disposed) return
    disposed = true
    listeners.clear()
    agentPosts.clear()
    for (const subscription of subscriptions) subscription.dispose()
    document.removeEventListener('visibilitychange', seen)
    allowHeldKeys()
    for (const type of USE_EVENTS) view.removeEventListener(type, used)
    view.removeEventListener('pagehide', dispose)
    input.clear()
    settling.stop()
    client.dispose()
    player.stop()
    store.stop()
  }

  subscriptions.push(
    ...bridge.onPosts({
      state: (snapshot) => store.apply(snapshot),
      frame: (frame) => client.frame(frame),
      ended: (event) => client.ended(event),
      agent: agentPosts.receive
    })
  )
  subscriptions.push(idle.follow())
  if (kind === 'tab') {
    const watching = bridge.onFile((next) => {
      file = next
      update()
    })
    if (watching) subscriptions.push(watching)
  }
  document.addEventListener('visibilitychange', seen)
  for (const type of USE_EVENTS) view.addEventListener(type, used)
  view.addEventListener('pagehide', dispose)
  seen()
  idle.read()
  void store.refresh()

  const { takeControl, handBack } = control
  const { keyDown, keyUp, sendKeys, mods, pointer, releaseAll } = input
  const { openExternal, saveFile } = bridge

  return {
    kind,
    document,
    canvas,
    /** Orca's UI language. */
    locale: bridge.locale,
    store,
    request,
    /** The page's side of the secret store for saved logins and keys. */
    vault,
    onChange(listener: () => void): () => void {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    /** What the agent does on the picture on show. */
    onAgent: agentPosts.on,
    /** The shown Space with the newest lease known. */
    get space() { return shown.space() },
    get viewer() { return client.state },
    get busy() { return control.busy },
    /** False while pasokon is not ready: no input goes, and control cannot be taken. */
    get ready() { return input.ready() },
    /** True for a moment after that: the page is drawn as it was, and the picture says so. */
    get settling() { return settling.on },
    /** True while keys and the pointer go to the Space. */
    get controlling() { return input.controlling() },
    /** Why input last failed to arrive, until it works again or the lease moves. */
    get inputError() { return input.error },
    /** Why the last take or hand back failed, until the next try or the lease moves. */
    get leaseError() { return control.leaseError },
    get idleMinutes() { return idle.minutes },
    get file() { return file },
    /** Set by a surface that opens the external viewer; forgotten when the lease moves. */
    get externalOpened() { return control.externalOpened },
    set externalOpened(opened: boolean) { control.setExternalOpened(opened) },

    show: follow.show,
    showHere: follow.showHere,
    takeControl, handBack, keyDown, keyUp, sendKeys, mods, pointer, releaseAll, openExternal, saveFile,
    dispose
  }
}
