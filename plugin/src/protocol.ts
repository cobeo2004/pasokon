// The pasokon worker <-> UI contract. FROZEN 30 Dec 2026, agreed by both leads; project sync, setup and preview port added 2 Jan 2027, agreed by both leads.
// Changes need both.
// Shared by src/worker/** and src/ui/**. Types and constants only: no Node, no DOM, no side effects.
//
// Rules both sides rely on
// 1. A handler never throws a pasokon code. Orca passes only its own host codes through and turns
//    any other into `action_failed`, so every refusal comes back as `{ ok: false, error }`.
// 2. Posts can be dropped. State is a whole Snapshot with a rising `rev`; every heartbeat answers
//    the current `rev`, and the UI refetches when it is behind.
// 3. Nothing here is logged: input events, notes, clipboard results, frames, tokens.

import type { Vault } from './vault-protocol.ts'

/** Saved logins and keys: their types and constants. */
export * from './vault-protocol.ts'

export const PROTOCOL_VERSION = 1

/**
 * The `orca.secrets` key holding the page key. The worker writes a fresh random `pageKey` there
 * at each start and the pages read it there, because a request can also come from
 * `orca plugin dev request`. A missing, empty or wrong `pageKey` is `not_from_page`, and the page
 * then reads the secret once more and repeats the request once. Where Orca cannot encrypt its
 * store, `lease.take`, `lease.handBack`, `viewer.open`, `external.prepare`, `clipboard.send`,
 * `clipboard.fetch`, `space.run`, `orphan.run`, `space.create`, `space.logs`, `project.output`
 * and `credential.list` go on without a key, because a person must always be able to use them, and
 * `project.run`, `project.port`, `credential.save`, `credential.delete`, `credential.answer` and
 * `credential.leftOver` answer `not_supported`, as they also do when the store stopped working
 * after the start.
 */
export const PAGE_KEY_SECRET = 'pageKey'

/** Orca allows 200 posts per 10 s and 256 KiB of JSON per post, for the whole plugin. */
export const LIMITS = {
  /** 15 fps x 10 s = 150 posts, which leaves 50 for state. */
  maxFps: 15,
  /** Raw bytes of one frame. Base64 makes it 245,760 characters, under 262,144 with its envelope. */
  maxFrameBytes: 184_320,
  /** Snapshot posts are coalesced to one per this many ms, except a lease change (sent at once). */
  snapshotMinGapMs: 500,
  heartbeatMs: 2_000,
  /** The worker closes a viewer it has not heard from for this long. */
  viewerSilenceMs: 7_000,
  maxInputEvents: 64,
  maxAgentActions: 16,
  maxNoteChars: 2_000,
  maxReasonChars: 500,
  maxLogLines: 200
} as const

export const PROFILES = {
  /** Sidebar preview. */
  panel: { maxDimension: 960, maxFps: 12 },
  /** Full tab. */
  tab: { maxDimension: 1600, maxFps: 15 },
  /** Sidebar with no person or agent active for five minutes: one still image every two seconds. */
  idle: { maxDimension: 960, maxFps: 0.5 }
} as const
export type Profile = keyof typeof PROFILES

// ---------------------------------------------------------------- results

export type ErrorCode =
  | 'not_ready' // the sidecar is missing, stopped or the wrong version: show Setup
  | 'space_not_found'
  | 'space_not_running'
  | 'space_busy' // another operation is running on this Space
  | 'space_limit_reached'
  | 'not_enough_memory' // the message names the shortfall; only Stop frees memory, Suspend does not
  | 'stale_lease' // the lease moved on: drop the input and use the next Snapshot
  | 'viewer_gone' // displaced or timed out: open a new viewer to go on
  | 'viewer_elsewhere' // another viewer is live and `takeOver` was false: ask again later, taking nothing over
  | 'no_local_workspace' // a full tab needs a workspace on this computer
  | 'not_supported'
  | 'invalid_input'
  | 'too_large'
  | 'backend_failed'
  | 'sync_too_large' // the workspace is over the sync cap: details are in `Project.failure` only, since a refused request carries code and message
  | 'sync_failed' // a sync failed; before its last step the old `/workspace` stays, in it the next sync repairs
  | 'setup_failed' // a setup command failed; its output is in `project.output`
  | 'server_failed' // the dev server did not start or did not answer
  | 'manifest_invalid' // `.pasokon.json` is not valid; details are in `Project.failure` only, since a refused request carries code and message
  | 'human_in_control' // the person is in control: hand back first
  | 'port_blocked' // the Mac port is in use, reserved or belongs to another service
  | 'not_from_page' // the page key is wrong: read the secret again and repeat once
  | 'approval_ended' // the question for a credential has ended: nothing was changed
  | 'credential_not_found'
  | 'credential_name_taken'
  // These three are what an agent gets; a `Project.failure` can carry them.
  | 'credential_approval_denied'
  | 'credential_approval_timeout'
  | 'origin_mismatch'
  | 'draft_gone' // no draft key holds that `secretsId`: write a new draft and save once more

export type Failure = {
  code: ErrorCode
  /** One plain sentence for the person. No stack trace, path to a secret, or token. */
  message: string
}
export type Result<T = null> = { ok: true; value: T } | { ok: false; error: Failure }

// ---------------------------------------------------------------- state

/** Rises by one each time the owner changes. Input that names an older epoch is refused. */
export type Lease =
  | { owner: 'agent'; epoch: number; agent: { label: string; lastActionAt: number } | null }
  | {
      owner: 'agent_requested_human'
      epoch: number
      agent: { label: string }
      /** Written by an agent: show as plain text only. */
      reason: string
      requestedAt: number
      expiresAt: number
    }
  | {
      owner: 'human'
      epoch: number
      since: number
      /** Set when this began as an agent's request. `waiting` turns false once it times out. */
      request: { agentLabel: string; reason: string; waiting: boolean } | null
    }

export type SpaceOp =
  | 'creating' | 'starting' | 'restarting' | 'suspending' | 'resuming' | 'stopping' | 'resetting' | 'deleting'

export type SpaceStatus =
  | { kind: 'running' }
  | { kind: 'suspended'; why: 'idle' | 'person' }
  | { kind: 'stopped' }
  | { kind: 'busy'; op: SpaceOp; detail?: string }
  | { kind: 'failed'; message: string }

export type Backend = 'docker' | 'remote' | 'lume'

/** The project side of a Space: what is synced, what runs, and the one Mac port it may open. */
export type Project = {
  /** What `/workspace` holds; null before the first sync. */
  synced: { workspace: { id: string; name: string }; at: number; files: number; bytes: number } | null
  /**
   * `.pasokon.json` of the computer's own workspace, or of the one a person last synced there.
   * Null while neither is known: the service does not know yet which workspace would be copied,
   * so only Sync shows. With `ok`, `start` says whether the project has a start command.
   */
  manifest:
    | { kind: 'none' }
    | { kind: 'ok'; previewPort: number | null; start: boolean }
    | { kind: 'invalid'; details: string[] }
    | null
  /** The sync, setup or server start running now, if any. */
  job: {
    step: 'checking' | 'copying' | 'setup' | 'starting'
    by: 'person' | 'agent'
    startedAt: number
    /** Files done and total, while copying; null in the other steps. */
    done: number | null
    total: number | null
  } | null
  /** The setup ran through for what is synced now. */
  ready: boolean
  /** The dev server if one is known, with its ready address as plain text; null when none. */
  server: { state: 'running' | 'exited'; url: string | null } | null
  /**
   * The last run that failed. Cleared by the next run or `dismiss`.
   * `details` are plain text (a field path, the count and the cap); `output` says whether `project.output` has lines.
   */
  failure: { code: ErrorCode; message: string; details: string[]; output: boolean } | null
  /** The one Mac port this computer may open, 1024 to 49151; null when none. Docker only. */
  port: number | null
}

export type Space = {
  id: string
  name: string
  backend: Backend
  guest: 'linux' | 'macos' | 'windows'
  /** `workspace.list` id of the bound workspace; null for a standalone Space. */
  workspace: { id: string; name: string } | null
  /** Name of the workspace this Space lost, until the person answers with `keep` or `delete`. */
  removedWorkspace: string | null
  status: SpaceStatus
  lease: Lease
  lastActiveAt: number
  can: { teleport: boolean; clipboard: boolean; externalViewer: boolean; reset: boolean; suspend: boolean }
  /** Project sync, setup, server and port state; null while nothing is known yet. */
  project: Project | null
}

/** A labelled runtime that no stored Space owns. */
export type Orphan = {
  runtimeId: string
  backend: Backend
  label: string
  createdAt: number | null
  running: boolean
  /** Name of the workspace its label points at, when that workspace still exists. */
  workspaceName: string | null
}

export type CheckId = 'orca' | 'sidecar' | 'path' | 'docker' | 'memory' | 'image' | 'lume' | 'secrets'
export type HealthCheck = {
  id: CheckId
  title: string
  status: 'ok' | 'checking' | 'failed' | 'optional_missing'
  /** What is wrong, in one sentence. Empty when ok. */
  detail: string
  /** `command` is copied by the person; `action` is run by the worker through `setup.run`. */
  fix: { kind: 'command'; command: string } | { kind: 'action'; label: string } | null
  /** Set while an `action` runs, such as pulling the desktop image. 0 to 1, or null if unknown. */
  progress: number | null
}

export type Snapshot = {
  protocol: number
  rev: number
  /**
   * `checking` only before the first result and while rechecking after `blocked`, never for a routine
   * recheck: anything but `ok` stops the person's input. Once `ok`, `blocked` means no desktop can be
   * used; any other failed check shows on its own line.
   */
  health: { state: 'ok' | 'checking' | 'blocked'; checks: HealthCheck[] }
  spaces: Space[]
  orphans: Orphan[]
  /** The focused workspace, and whether it can have a Space (local ones only). */
  focused: { id: string; name: string; local: boolean } | null
  running: { count: number; max: number }
  /** Saved logins and keys. Null: this pasokon has none yet, and the page shows nothing of them. */
  vault: Vault | null
}

// ---------------------------------------------------------------- viewer

export type FrameCodec = 'h264' | 'jpeg'

export type Frame = {
  viewerId: string
  /** Rises when the encoder restarts or the size changes; its first frame is a key frame. */
  epoch: number
  /** Rises by one per frame posted, so a gap means a dropped post. */
  seq: number
  codec: FrameCodec
  /** h264: one Annex B access unit; a key frame carries its SPS and PPS. Always true otherwise. */
  key: boolean
  width: number
  height: number
  timestampUs: number
  /** Base64. */
  data: string
}

export type ViewerEnd = 'displaced' | 'space_stopped' | 'timed_out' | 'stream_failed' | 'sidecar_lost'

export type Modifier = 'shift' | 'control' | 'alt' | 'meta'
export type InputEvent =
  /** x and y are 0 to 1 across the frame, so they do not depend on size, zoom or pixel ratio. */
  | { kind: 'move'; x: number; y: number; mods: Modifier[] }
  | { kind: 'button'; button: 'left' | 'middle' | 'right'; down: boolean; x: number; y: number; mods: Modifier[] }
  | { kind: 'scroll'; x: number; y: number; dx: number; dy: number; mods: Modifier[] }
  /** `key` and `code` as KeyboardEvent gives them, after Command is mapped to Control. */
  | { kind: 'key'; key: string; code: string; down: boolean; repeat: boolean; mods: Modifier[] }
export type AgentActionKind =
  | 'move' | 'click' | 'double_click' | 'right_click' | 'drag' | 'scroll' | 'type' | 'key'
/** What the agent does with the mouse and keyboard, for showing only. Never the text or the key. */
export type AgentAction = {
  /** Rises by one per action within a viewer; a gap means that some were left out. */
  seq: number
  /** Milliseconds since 1970, when the action began. Only for the spacing inside one post. */
  at: number
  kind: AgentActionKind
  /** 0 to 1 across the frame, as in InputEvent. For type and key: the last known place. Null when no place is known. */
  x: number | null
  y: number | null
  /** Where a drag ends. Only for 'drag'. */
  toX?: number
  toY?: number
}

export type TeleportApp = { id: string; name: string }
export type TeleportPlan = {
  planId: string
  items: { id: string; label: string; bytes: number; sensitive: boolean }[]
}

declare module 'orca' {
  interface PluginRequests {
    'state.get': { output: Snapshot }

    'setup.recheck': { output: Result }
    /** Runs a check's `action`. Progress arrives on the check itself. */
    'setup.run': { input: { check: CheckId }; output: Result }
    /** The worker copies its own command text, so the UI never supplies a string to copy. */
    'setup.copyCommand': { input: { check: CheckId }; output: Result }

    /** The token goes straight to `orca.secrets` and is never echoed or logged.
     *  `pageKey` is asked for as at `lease.take`: it adds a computer. */
    'space.create': {
      input: {
        name: string
        workspaceId: string | null
        source: { kind: 'docker' } | { kind: 'remote'; url: string; token: string }
        pageKey: string | null
      }
      output: Result<{ spaceId: string }>
    }
    /** `stop` keeps files, closes apps and frees memory. `suspend` keeps apps open and frees none.
     *  `keep` clears `removedWorkspace` and leaves the Space standalone; safe to call twice.
     *  `pageKey` is asked for as at `lease.take`: delete and reset lose files and work. */
    'space.run': {
      input: { spaceId: string; op: 'start' | 'restart' | 'suspend' | 'resume' | 'stop' | 'reset' | 'delete' | 'keep'; pageKey: string | null }
      output: Result
    }
    /** `pageKey` is asked for as at `lease.take`: the lines are the computer's console. */
    'space.logs': { input: { spaceId: string; pageKey: string | null }; output: Result<{ lines: string[]; truncated: boolean }> }
    'orphan.run': {
      input: { runtimeId: string; op: 'reattach' | 'stop' | 'delete'; pageKey: string | null }
      output: Result<{ spaceId: string | null }>
    }

    /**
     * Answers once the backend holds the lease for the person. Safe to call twice.
     * `pageKey` on `lease.take`, `lease.handBack`, `viewer.open`, `external.prepare`,
     * `clipboard.send`, `clipboard.fetch`, `space.run`, `orphan.run`, `space.create`,
     * `space.logs`, `project.output` and `credential.list` is the key the page read, or null
     * where it has none.
     */
    'lease.take': {
      input: { spaceId: string; pageKey: string | null }
      /**
       * Taking a paused Space also starts it. `startError` says why that start was refused; the
       * person has control all the same.
       */
      output: Result<{ lease: Lease; startError?: Failure }>
    }
    /** Also releases every held key and button first. Allowed from `agent_requested_human` too. */
    'lease.handBack': { input: { spaceId: string; epoch: number; note: string; pageKey: string | null }; output: Result<{ lease: Lease }> }

    /** One viewer streams at a time in the whole plugin. With `takeOver` (a person asked) opening one ends the
     *  other as `displaced`; without it (the UI reconnecting) a live viewer elsewhere refuses this one. An open always replaces
     *  a viewer from its own surface (`context.panel.id`), whatever `takeOver` says. */
    'viewer.open': {
      input: { spaceId: string; profile: Profile; codecs: FrameCodec[]; takeOver: boolean; pageKey: string | null }
      output: Result<{ viewerId: string }>
    }
    'viewer.setProfile': { input: { viewerId: string; profile: Profile }; output: Result }
    'viewer.heartbeat': {
      input: { viewerId: string | null; lastSeq: number; needKey: boolean }
      output: { rev: number; viewer: 'live' | 'gone' }
    }
    /** Frees the slot as soon as it arrives. Closing a viewer that is already gone is ok. */
    'viewer.close': { input: { viewerId: string }; output: Result }
    /** In order, one request in flight per viewer. Refused whole when `epoch` is stale. */
    'viewer.input': {
      input: { viewerId: string; epoch: number; events: InputEvent[] }
      output: Result
    }

    /** Opens the Space's full tab through `editor.open`. */
    'tab.open': { input: { spaceId: string }; output: Result }
    /** A single-use loopback http URL. View only unless the person holds the lease. Hand back cuts it off. */
    'external.prepare': { input: { spaceId: string; pageKey: string | null }; output: Result<{ url: string; expiresAt: number }> }

    /** The contents stay in the worker and the Space; the UI only learns the size. */
    'clipboard.send': { input: { spaceId: string; pageKey: string | null }; output: Result<{ bytes: number }> }
    'clipboard.fetch': { input: { spaceId: string; pageKey: string | null }; output: Result<{ bytes: number }> }

    'teleport.apps': { input: { spaceId: string }; output: Result<{ apps: TeleportApp[] }> }
    'teleport.plan': { input: { spaceId: string; appId: string }; output: Result<TeleportPlan> }
    /** `include` names exactly the items the person ticked. */
    'teleport.run': { input: { spaceId: string; planId: string; include: string[] }; output: Result }

    /**
     * `sync` copies the workspace into `/workspace` and takes the computer's workspace or the one
     * in focus; `setup` is sync, setup commands, start and wait for the ready address, and takes
     * the computer's workspace or the one last synced there; `start` is only the last two.
     * `workspaceId` is a non-empty string for `sync` and `setup`, and null for `start`, `stop`,
     * `cancel` and `dismiss`; anything else is `invalid_input`. `pageKey` is checked before the
     * rest: a missing, empty or wrong key is `not_from_page`, and the page then reads the secret
     * once more and repeats the request once. Where Orca cannot encrypt its store the answer is
     * `not_supported` instead, and the page shows it. Answers once accepted, in under 5 s; the rest comes
     * with the Snapshot. While the person has control, `sync`, `setup` and `start` are refused
     * with `human_in_control`, while `stop`, `cancel`, `dismiss` and `project.port` still work.
     * Take Control cancels a running job with `human_in_control`; the old `/workspace` stays unless
     * the copy's short last step had begun.
     */
    'project.run': {
      input: {
        spaceId: string
        op: 'sync' | 'setup' | 'start' | 'stop' | 'cancel' | 'dismiss'
        workspaceId: string | null
        pageKey: string
      }
      output: Result
    }
    /**
     * The output of the last failed setup or server run, as plain lines; never logged.
     * `pageKey` is asked for as at `space.logs`: the lines can hold what a project prints.
     */
    'project.output': {
      input: { spaceId: string; pageKey: string | null }
      output: Result<{ lines: string[]; truncated: boolean }>
    }
    /**
     * Allows this one Mac port (1024 to 49151), or clears it with null. Docker only. `pageKey` is
     * checked before the rest: a missing, empty or wrong key is `not_from_page`, and the page then
     * reads the secret once more and repeats the request once; where Orca cannot encrypt its store
     * the answer is `not_supported` instead. `project.port` still works while the person has control.
     */
    'project.port': { input: { spaceId: string; port: number | null; pageKey: string }; output: Result }
  }

  interface PluginPanelEvents {
    'state.changed': Snapshot
    /** Posted only to the viewer's own frame (`{ panel }`). */
    'viewer.frame': Frame
    'viewer.ended': { viewerId: string; why: ViewerEnd; message: string }
    /** Posted only to the viewer's own frame. An empty list means: hide the pointer now. */
    'viewer.agent': { viewerId: string; actions: AgentAction[] }
  }
}
