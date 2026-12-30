// Wires one surface together: the store, the viewer client, the player, the input queue and the keys
// (ui-plan sections 3 to 5). This is the only place that touches `orca`. The panel and the full tab
// build on what it returns.

import type { OrcaFrameApi, SaveAsOptions } from 'orca/frame'
import type { Failure, InputEvent, Lease, Result, Snapshot, Space } from '../../protocol.ts'
import { createInputQueue } from '../core/input/input-queue.ts'
import { createKeys, type KeyPress } from '../core/input/keys.ts'
import { errorText, fail } from '../core/result.ts'
import { createStore, NO_SELECTION, pickSpace, type Request, type Selection } from '../core/state/store.ts'
import { createViewerClient } from '../core/viewer/viewer-client.ts'
import { stopHeldKeys } from './elements/held-keys.ts'
import { createPlayer } from './screen/player.ts'

/** Which Space to show. `file` is the full tab's document: undefined until it arrives. */
export type Choose = (snapshot: Snapshot, selection: Selection, file: string | null | undefined) => Selection

export type Surface = ReturnType<typeof createSurface>

/**
 * Where the default 30 s is too long. Input that takes this long is as good as lost, and nothing
 * more goes until it is answered. The worker gives up on an open after 8 s. A heartbeat or a
 * `state.get` that takes this long is how a worker that stopped answering is noticed.
 */
const TIMEOUTS: Partial<Record<string, { timeoutMs: number }>> = {
  'state.get': { timeoutMs: 5_000 },
  'viewer.heartbeat': { timeoutMs: 5_000 },
  'viewer.input': { timeoutMs: 5_000 },
  'viewer.open': { timeoutMs: 10_000 }
}
const IDLE_SETTING = 'idleSuspendMinutes'
/** The picture's shape before the first frame: 16:10. */
const BLANK = { width: 1280, height: 800 }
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
  const setTimer = (run: () => void, ms: number) => {
    const timer = view.setTimeout(run, ms)
    return () => view.clearTimeout(timer)
  }
  const bridge = orca.plugin as unknown as {
    request(name: string, input?: unknown, options?: { timeoutMs: number }): Promise<unknown>
  }
  const request = ((name: string, input?: unknown) => bridge.request(name, input, TIMEOUTS[name])) as Request
  /** A request that answers a failure instead of throwing. */
  const ask = <T>(answer: Promise<Result<T>>): Promise<Result<T>> =>
    answer.catch(() => fail<T>('backend_failed', errorText('backend_failed')))

  const canvas = document.createElement('canvas')
  canvas.width = BLANK.width
  canvas.height = BLANK.height
  canvas.tabIndex = 0
  canvas.className = 'pk-canvas'

  const listeners = new Set<() => void>()
  const subscriptions: { dispose(): void }[] = []
  let selection = NO_SELECTION
  /** The Space the viewer client was last opened for. */
  let followed: string | null = null
  /**
   * Opening the surface and picking a Space are a person asking; what follows by itself is not. When
   * the ask not yet acted on was made: the viewer client says how long one holds.
   */
  let askedAt: number | null = now()
  /** A lease answer that the Snapshot has not caught up with. */
  let answered: { spaceId: string; lease: Lease } | null = null
  let busy: 'taking' | 'handing' | null = null
  let externalOpened = false
  let inputError: string | null = null
  /** True while pointer movement is all that `inputError` is about. */
  let onlyMovesLost = false
  /** How often typing has been dropped here: what left before a drop cannot answer for it. */
  let drops = 0
  let leaseError: string | null = null
  /** Why the start that came with taking control was refused. It holds only while the Space is paused. */
  let startError: string | null = null
  let idleMinutes: number | null = null
  let file: string | null | undefined
  let boundSpace: Space | null = null
  let boundLease = ''
  let boundInput = ''
  /** True while what is held is owed to the Space, until it can be sent. */
  let paused = false
  let wasLost = false
  let wasReady = false
  let keys = createKeys('linux')
  let disposed = false

  function changed(): void {
    for (const listener of listeners) listener()
  }

  function shownSpace(): Space | null {
    const found = store.snapshot?.spaces.find((space) => space.id === selection.shownId)
    if (!found) return null
    const newer = answered?.spaceId === found.id && answered.lease.epoch > found.lease.epoch
    return newer ? { ...found, lease: answered!.lease } : found
  }

  /** False while pasokon is not ready: what is held may still be let go, and nothing new may go. */
  const ready = () => store.snapshot?.health.state === 'ok'

  /** False while contact is lost or the Space is not running: nothing may be sent to it. */
  const reachable = () => !store.lost && shownSpace()?.status.kind === 'running'

  /** What was typed and never got there is said, as any other lost input is. */
  function sayLost(): void {
    inputError = errorText('backend_failed')
    onlyMovesLost = false
    drops++
  }

  /**
   * Input belongs to one lease and one viewer. When either moves on, what waits and what is held go:
   * the backend has released it, and none of it may arrive under a later epoch. While the same lease
   * and viewer cannot be reached the Space still holds what it held, so its release is owed.
   */
  function bind(): void {
    const space = shownSpace()
    const lease = space ? `${space.id}:${space.lease.owner}:${space.lease.epoch}` : ''
    if (lease !== boundLease) {
      // The external viewer closes on a hand back: of the person's control, or of an agent's request
      // that nobody took. Not when control comes to the person.
      const handedBack =
        boundSpace?.lease.owner === 'human' ||
        (boundSpace?.lease.owner === 'agent_requested_human' && space?.lease.owner === 'agent')
      if (space?.id !== boundSpace?.id || handedBack) externalOpened = false
      boundSpace = space
      boundLease = lease
      keys = createKeys(space?.guest ?? 'linux')
      inputError = null
      leaseError = startError = null
    }
    if (space?.status.kind !== 'suspended') startError = null
    const input = `${lease}:${client.viewerId}`
    const cut = !reachable()
    const turned = wasReady !== ready()
    wasReady = ready()
    if (input !== boundInput) {
      boundInput = input
      paused = cut
      queue.clear()
      keys.reset()
    } else if (cut !== paused) {
      paused = cut
      keys.reset()
      if (cut) queue.pause()
      else if (busy !== 'handing') queue.releaseAll()
    } else if (turned && !cut) {
      // What waits may not go once pasokon is not ready, though a hand back is draining it. Coming
      // back it gives the releases their tries afresh: the first one sent then may fail too.
      if (queue.pause() && !ready()) sayLost()
      // Once for each change: asked again, it would stop the retries of releases that failed. As it
      // comes back, this sends those that ran out of tries. A hand back lets go by itself.
      if (busy !== 'handing') queue.releaseAll()
      keys.reset()
    }
  }

  const controlling = () =>
    ready() && reachable() && busy !== 'handing' && client.state.kind === 'live' && shownSpace()?.lease.owner === 'human'

  /** Watches the chosen Space. The client itself reopens one that stops and starts again. */
  function follow(): void {
    const snapshot = store.snapshot
    if (!snapshot) return
    // A lease answer counts here too, or a Snapshot made before it could leave the Space just taken.
    const known = shownSpace()
    const spaces = snapshot.spaces.map((space) => (known && space.id === known.id ? known : space))
    selection = choose({ ...snapshot, spaces }, selection, file)
    if (followed !== null && selection.shownId !== followed) {
      followed = null
      client.close()
      canvas.width = BLANK.width // also clears the old picture
      canvas.height = BLANK.height
    }
    client.onSnapshot(snapshot)
    const space = shownSpace()
    if (!followed && space?.status.kind === 'running' && snapshot.health.state === 'ok') {
      followed = space.id
      client.open(space.id, askedAt !== null, askedAt ?? undefined)
    }
    // An ask is for this moment only, or a Space that starts much later would take the picture from
    // another surface. The tab's moment is when its file is in.
    if (kind === 'panel' || file !== undefined) askedAt = null
  }

  function update(): void {
    if (disposed) return
    follow()
    bind()
    const back = wasLost && !store.lost
    wasLost = store.lost
    if (back) client.contactBack()
    changed()
  }

  /** A stale lease says nothing: the next Snapshot shows who has control. */
  function refused<T>(spaceId: string, result: Result<T>): void {
    // One Space's failure is not said on another.
    if (!result.ok && result.error.code !== 'stale_lease' && selection.shownId === spaceId) leaseError = result.error.message
  }

  /** A lease answer counts at once. A fresh `state.get` then has the last word. */
  function accept(spaceId: string, lease: Lease): void {
    const mine = { spaceId, lease }
    answered = mine
    update()
    request('state.get').then(
      (snapshot) => {
        if (disposed) return
        if (answered === mine) answered = null
        store.apply(snapshot)
        update()
      },
      () => {} // the answer stands until a Snapshot with its epoch arrives
    )
  }

  const store = createStore({ request, now, setTimer, onChange: update })

  const player = createPlayer({
    canvas,
    VideoDecoder: view.VideoDecoder,
    EncodedVideoChunk: view.EncodedVideoChunk,
    createImageBitmap: (blob) => view.createImageBitmap(blob),
    requestAnimationFrame: (run) => view.requestAnimationFrame(run),
    now,
    onNeedKey: () => client.needKey(),
    onJpegOnly: () => {
      if (followed) client.open(followed, false)
    }
  })

  const client = createViewerClient({
    request,
    now,
    setTimer,
    surface: kind,
    codecs: () => player.codecs(),
    onFrame: (frame) => player.push(frame),
    onState: (state) => {
      if (state.kind !== 'live') player.stop() // the canvas keeps its last picture
      bind()
      changed()
    },
    onRev: (rev, sentAt) => store.noteRev(rev, sentAt),
    // Only a failed `state.get` says contact is lost, and once it is, the store's retries keep time.
    onUnanswered: () => {
      if (!store.lost) void store.refresh()
    }
  })

  const queue = createInputQueue({
    now,
    setTimer,
    send: async (events) => {
      const viewerId = client.viewerId
      const lease = shownSpace()?.lease
      // `bind` empties the queue when either moves, so these are what the events were made under.
      if (!viewerId || lease?.owner !== 'human') return fail('stale_lease', errorText('stale_lease'))
      const before = drops
      const result = await request('viewer.input', { viewerId, epoch: lease.epoch, events })
      // Lost movement is made good by any input. After more than that, a move, or a release getting
      // through that we may have owed, says nothing of what was lost.
      const news = () => events.some((e) => e.kind !== 'move' && (!('down' in e) || e.down))
      if (result.ok && before === drops && inputError !== null && (onlyMovesLost || news())) {
        inputError = null
        changed()
      }
      return result
    },
    onError: (failure, movesOnly) => {
      onlyMovesLost = movesOnly && (inputError === null || onlyMovesLost)
      inputError = failure.message
      changed()
    }
  })

  /** True when input may be sent now. Always asked before anything joins the queue. */
  function open(): boolean {
    bind()
    return controlling()
  }

  function readIdle(): void {
    const apply = (value: unknown) => {
      const next = typeof value === 'number' && Number.isInteger(value) && value > 0 ? value : null
      if (next === idleMinutes || disposed) return
      idleMinutes = next
      changed()
    }
    // Without the capability the sentence does not name a time.
    orca.settings.get(IDLE_SETTING).then(apply, () => apply(null))
  }

  const seen = () => client.setVisible(document.visibilityState !== 'hidden')
  const used = () => client.activity()

  const allowHeldKeys = stopHeldKeys(document)

  function dispose(): void {
    if (disposed) return
    disposed = true
    listeners.clear()
    for (const subscription of subscriptions) subscription.dispose()
    document.removeEventListener('visibilitychange', seen)
    allowHeldKeys()
    for (const type of USE_EVENTS) view.removeEventListener(type, used)
    view.removeEventListener('pagehide', dispose)
    queue.clear()
    client.dispose()
    player.stop()
    store.stop()
  }

  subscriptions.push(
    orca.plugin.on('state.changed', (snapshot) => store.apply(snapshot)),
    orca.plugin.on('viewer.frame', (frame) => client.frame(frame)),
    orca.plugin.on('viewer.ended', (event) => client.ended(event))
  )
  subscriptions.push(orca.settings.onDidChange(readIdle))
  if (kind === 'tab' && orca.document) {
    subscriptions.push(
      orca.document.onDidChange((next) => {
        file = next.content.kind === 'text' ? next.content.text : null
        update()
      })
    )
  }
  document.addEventListener('visibilitychange', seen)
  for (const type of USE_EVENTS) view.addEventListener(type, used)
  view.addEventListener('pagehide', dispose)
  seen()
  readIdle()
  void store.refresh()

  return {
    kind,
    document,
    canvas,
    /** Orca's UI language. */
    locale: orca.locale,
    store,
    request,
    onChange(listener: () => void): () => void {
      listeners.add(listener)
      return () => void listeners.delete(listener)
    },
    /** The shown Space with the newest lease known. */
    get space() {
      return shownSpace()
    },
    get viewer() {
      return client.state
    },
    get busy() {
      return busy
    },
    /** False while pasokon is not ready: no input goes, and control cannot be taken. */
    get ready() {
      return ready()
    },
    /** True while keys and the pointer go to the Space. */
    get controlling() {
      return controlling()
    },
    /** Why input last failed to arrive, until it works again or the lease moves. */
    get inputError() {
      return inputError
    },
    /** Why the last take or hand back failed, until the next try or the lease moves. */
    get leaseError() {
      return leaseError ?? startError
    },
    get idleMinutes() {
      return idleMinutes
    },
    get file() {
      return file
    },
    /** Set by a surface that opens the external viewer; forgotten when the lease moves. */
    get externalOpened() {
      return externalOpened
    },
    set externalOpened(opened: boolean) {
      externalOpened = opened
      changed()
    },

    /** The person picked a Space. */
    show(spaceId: string): void {
      const snapshot = store.snapshot
      if (!snapshot) return
      askedAt = now()
      const gone = client.state.kind === 'ended' || client.state.kind === 'failed'
      selection = pickSpace(snapshot, spaceId)
      if (spaceId === followed && gone) client.open(spaceId, true)
      update()
    },
    /** Show here, and Try again: the person asks for the picture. */
    showHere(): void {
      if (followed) client.open(followed, true)
    },

    async takeControl(): Promise<Result<{ lease: Lease; startError?: Failure }>> {
      const space = shownSpace()
      if (!space || busy) return fail('space_busy', errorText('space_busy'))
      busy = 'taking'
      leaseError = startError = null
      changed()
      const result = await ask(request('lease.take', { spaceId: space.id }))
      busy = null
      if (result.ok) {
        accept(space.id, result.value.lease)
        if (selection.shownId === space.id) canvas.focus({ preventScroll: true })
        const why = result.value.startError
        if (why && !onStartRefused?.(space.id, why) && selection.shownId === space.id) {
          startError = why.message
          changed()
        }
      } else {
        refused(space.id, result)
        update()
      }
      return result
    },

    async handBack(note: string): Promise<Result<{ lease: Lease }>> {
      const space = shownSpace()
      if (!space || busy || space.lease.owner === 'agent') return fail('space_busy', errorText('space_busy'))
      busy = 'handing' // no more input from here on
      leaseError = startError = null
      changed()
      if (reachable()) queue.releaseAll()
      keys.reset()
      // Hand back even if this does not drain: the backend releases what is held when the lease moves.
      await queue.drain().catch(() => {})
      // Nothing more may leave once it is asked for, a release being tried again included.
      const dropped = queue.pause()
      const result = await ask(request('lease.handBack', { spaceId: space.id, epoch: space.lease.epoch, note }))
      busy = null
      if (result.ok) accept(space.id, result.value.lease)
      else {
        if (result.error.code === 'stale_lease') void store.refresh()
        else if (dropped && selection.shownId === space.id) sayLost()
        refused(space.id, result)
        update()
        // The person still has the Space, unless the lease moved, so what is owed goes now.
        if (reachable() && result.error.code !== 'stale_lease') queue.releaseAll()
      }
      return result
    },

    keyDown(event: KeyPress): void {
      if (open()) for (const next of keys.down(event)) queue.push(next)
    },
    /** `leave` says Control+Option was let go alone: give the keyboard back to Orca. */
    keyUp(event: KeyPress): { leave: boolean } {
      if (!open()) return { leave: false }
      const { events, leave } = keys.up(event)
      for (const next of events) queue.push(next)
      return { leave }
    },
    /**
     * A chord from a menu, queued as it is. Whatever is held is let go first, so it cannot join the
     * chord. False, with nothing queued, when input may not go to the Space.
     */
    sendKeys(events: readonly InputEvent[]): boolean {
      if (!open()) return false
      queue.releaseAll()
      keys.reset()
      for (const next of events) queue.push(next)
      return true
    },
    /** The modifiers of a pointer event, as the Space should see them. */
    mods(flags: Parameters<typeof keys.mods>[0]) {
      return keys.mods(flags)
    },
    pointer(event: InputEvent): void {
      if (open()) queue.push(event)
    },
    /** For blur: lets go of everything held, now or, where it cannot go yet, when it can. */
    releaseAll(): void {
      bind()
      if (reachable() && busy !== 'handing') queue.releaseAll()
      keys.reset()
    },

    /** Nothing is awaited first: Orca refuses a call that no longer comes from the person's press. */
    openExternal(url: string) {
      return orca.shell ? orca.shell.openExternal(url) : Promise.reject(new Error('not_supported'))
    },
    saveFile(options: SaveAsOptions) {
      return orca.files ? orca.files.saveAs(options) : Promise.reject(new Error('not_supported'))
    },

    dispose
  }
}
