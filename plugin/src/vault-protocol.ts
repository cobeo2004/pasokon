// Saved logins and keys in the pasokon worker <-> UI contract, added 3 Jan 2027, agreed by both
// leads. Part of protocol.ts, which re-exports all of it: import from there. Changes need both.
// Shared by src/worker/** and src/ui/**. Types and constants only: no Node, no DOM, no side effects.
//
// Rules both sides rely on
// 1. A secret is in no request, answer, Snapshot, post, log or error. It is in `orca.secrets`, and
//    in the field of the page where the person types it or asked to see it.
// 2. Every value in `orca.secrets` is JSON text.
// 3. `credential:<id>` holds a StoredSecret: only the worker writes it, the page only reads it, for
//    Show. `draft:0` to `draft:7` hold a StoredDraft: the page writes it and the worker deletes it.
//    A page whose save is refused or not answered deletes its draft, if the stored `id` is still
//    its own: it never deletes another draft.
// 4. Nothing here is logged.

import type { Result } from './protocol.ts'

export const CREDENTIAL_SECRET_PREFIX = 'credential:'
export const DRAFT_SECRETS = ['draft:0', 'draft:1', 'draft:2', 'draft:3', 'draft:4', 'draft:5', 'draft:6', 'draft:7'] as const
/** A draft older than this may be written over. */
export const DRAFT_STALE_MS = 5 * 60_000

export const VAULT_LIMITS = {
  nameChars: 64,
  notesChars: 1_000,
  origins: 20,
  hosts: 20,
  headerChars: 64,
  schemeChars: 32,
  settings: 50,
  settingNameChars: 128,
  credentials: 200,
  /** One credential's secrets together: the UTF-8 bytes of the JSON text of `fields`. */
  secretBytes: 32_768,
  targetChars: 8_192,
  agentLabelChars: 64,
  totpSecretMinChars: 16,
  totpSecretMaxChars: 128,
  /**
   * A test setting's value shorter than this can't be hidden from output, since it would match everywhere. The form
   * says: `Values shorter than 6 characters are not hidden in output.`
   */
  hiddenValueMinChars: 6,
  usernameChars: 256,
  originChars: 300,
  hostChars: 300,
  /**
   * All `credential:<id>` values together, as UTF-8 bytes of their JSON text, and the worker's `credentials` list
   * text too. Orca keeps 5 MiB for each plugin, counted encrypted and in base64, a third more than the text, and the
   * page key, the remote tokens and the drafts live there too. A save that would pass this is `too_large`
   * with `NO_ROOM_MESSAGE` and changes nothing, which can happen before `credentials` are saved.
   */
  storeBytes: 3_145_728
} as const

/** What that `too_large` says, in place of the code's usual words. */
export const NO_ROOM_MESSAGE = 'There is no room for this. Delete a credential first.'

// ---------------------------------------------------------------- credentials

/** A login for a web page, an API key, or test settings. It can't change after the first save. */
export type CredentialKind = 'login' | 'api_key' | 'env_bundle'

/**
 * One saved credential without its secrets. There are at most `VAULT_LIMITS.credentials`, and a list of them is
 * ordered by name.
 */
export type Credential = {
  id: string
  /**
   * 1 to `nameChars` of `A-Z a-z 0-9 . _ -` and inner spaces, the same rule as `credentials` in `.pasokon.json`,
   * which refers to it by name. Unique without regard to case among what one workspace can see: its own and those for
   * all workspaces.
   */
  name: string
  /** At most `notesChars`. The agent reads them: the form says so. */
  notes: string
  /** Null: all workspaces. The name of a removed workspace is its last known name. */
  workspace: { id: string; name: string } | null
  /**
   * `auto_allow_workspace` with no workspace is `invalid_input`: a credential for all workspaces always asks, and the
   * form does not offer the other.
   */
  policy: 'ask_per_session' | 'auto_allow_workspace'
  /** `target` comes from an agent: show it as plain text only. */
  lastUsed: { at: number; target: string } | null
  what:
    | {
        kind: 'login'
        /**
         * At least one, at most `origins`, each at most `originChars`: `https://`, or `http://` with `localhost` or
         * `127.0.0.1`; no path, user name or wildcard. Saved and returned in one form (lower case, no default port,
         * international names in their ASCII form), which the form shows after saving.
         */
        allowedOrigins: string[]
        /** At most `usernameChars`. */
        username: string
        /** Whether it has an authenticator secret. */
        totp: boolean
      }
    | {
        kind: 'api_key'
        /**
         * At least one, at most `hosts`, each at most `hostChars`: `host` or `host:port`, reached over https only; no
         * address in numbers, no `localhost`, no wildcard.
         */
        allowedHosts: string[]
        /**
         * A header name of at most `headerChars`. `Host`, `Content-Length`, `Transfer-Encoding`, `Connection` and
         * `Cookie` are refused; so are `Upgrade`, `TE`, `Trailer`, `Expect`, `Keep-Alive` and every `Proxy-` header.
         */
        header: string
        /** What stands before the key, such as `Bearer`: at most `schemeChars` visible characters, may be empty. */
        scheme: string
      }
    | {
        kind: 'env_bundle'
        /**
         * At least one, at most `settings`, all different: `[A-Za-z_][A-Za-z0-9_]*`, at most `settingNameChars`. A
         * name with no value, in the draft or already saved, is refused; a saved name that is no longer listed is
         * removed. A renamed setting needs its value again.
         */
        keys: string[]
      }
}

/**
 * What a save asks for. No secret: those go in a draft in `orca.secrets`. `workspaceId` is a known workspace or the
 * one already saved. `what.totp` means nothing here: the worker ignores it and works it out from the saved secret and
 * the draft's `totpSecret`.
 */
export type CredentialDraft = Pick<Credential, 'name' | 'notes' | 'policy'> & {
  workspaceId: string | null
  what: Credential['what']
}

// ---------------------------------------------------------------- approvals and the Snapshot

/**
 * A question waiting for the person. At most one waits per computer, because the asking call holds the computer. Its
 * notification names the computer and the credential, nothing else.
 *
 * What "session" means: this credential, on this computer, for exactly this target, until the service or the plugin
 * restarts or the person presses Revoke. Another address, host or command asks again. Saving or deleting the
 * credential ends its session approvals and its waiting question. So the button says `Allow for this session`, with
 * one line under it: `Until pasokon restarts, for this address only.` (host, command).
 * `credential.answer` for a question that has ended is `approval_ended` and changes nothing.
 */
export type Approval = {
  id: string
  spaceId: string
  /**
   * What the agent calls itself: cleaned, at most `agentLabelChars`, not proof. The text comes from an agent: show it
   * as plain text only, written as a name, never as part of a sentence of ours that could be taken for pasokon's
   * words.
   */
  agentLabel: string
  credential: { id: string; name: string; kind: CredentialKind }
  /**
   * `text` comes from an agent: show it as plain text only. It is always whole, never cut by the service: at most
   * `targetChars`, and a longer command is refused before anyone is asked. Control and text-direction characters
   * arrive written out (`\u{202e}`), so the text can't show something else than it is. A page that shortens it says
   * so and offers the whole text before Allow.
   */
  target: { kind: 'origin' | 'host' | 'command'; text: string }
  askedAt: number
  expiresAt: number
}

/** What the Snapshot says about credentials: what is needed at any time, never a secret and not the list. */
export type Vault = {
  /** `starting`: the worker has not read the store yet, and the page shows nothing that looks like an empty list. */
  state: 'starting' | 'ok' | 'unavailable'
  /** Goes up when the list changes; an open view asks for the list again. */
  rev: number
  approvals: Approval[]
  /** The session approvals in force, of all computers. */
  grants: number
  /**
   * Credentials of removed workspaces, until the person answers. Keep changes nothing else: they stay tied to that
   * workspace until the person edits them, and never become usable everywhere by themselves.
   */
  leftOver: { workspaceId: string; workspaceName: string; count: number }[]
}

// ---------------------------------------------------------------- what orca.secrets holds

export type SecretFields =
  | {
      kind: 'login'
      password: string
      /**
       * Base32, spaces allowed, `totpSecretMinChars` to `totpSecretMaxChars` characters. An `otpauth://` address is
       * refused with its own sentence.
       */
      totpSecret: string | null
    }
  | { kind: 'api_key'; token: string }
  | { kind: 'env_bundle'; values: Record<string, string> }

/** The secret `credential:<id>`. One credential's secrets together are at most `secretBytes`. */
export type StoredSecret = { v: 1; fields: SecretFields }

/**
 * The changed secrets, on their way from a page to the worker. An absent field keeps the saved one, and a null
 * `totpSecret` takes the authenticator away (no other field can be taken away). `env_bundle` holds only the changed
 * or new values. A first save needs every secret field, except that the authenticator secret may be missing.
 */
export type DraftFields =
  | { kind: 'login'; password?: string; totpSecret?: string | null }
  | { kind: 'api_key'; token?: string }
  | { kind: 'env_bundle'; values: Record<string, string> }

/**
 * The secret `draft:0` to `draft:7`. The keys are fixed because Orca's secret store cannot list its keys: a draft
 * under a random key could never be found again and deleted.
 * A page takes a key that is empty or whose `at` is more than `DRAFT_STALE_MS` old; if all are in use it says `Try
 * again in a moment.` After writing it reads the draft back and goes on only if the `id` is its own, since two
 * windows can pick the same key. `credential.save` sends that `id` as `secretsId`: 32 lower-case hex characters,
 * random. The worker looks through the eight keys for it, and empties all eight when it starts.
 * When none of the eight holds that `id`, because two windows wrote to one key or the worker started again, the save
 * is `draft_gone` and changes nothing. The page then writes a new draft and repeats the save once by itself. A page
 * deletes a draft only if the stored `id` is still its own.
 */
export type StoredDraft = { v: 1; id: string; at: number; fields: DraftFields }

// ---------------------------------------------------------------- requests

declare module 'orca' {
  /**
   * `credential.list` is soft at the page key, as `lease.take`. `save`, `delete`, `answer` and `leftOver` are strict,
   * as `project.run`: `not_from_page` without the key, `not_supported` where Orca cannot encrypt or its store stopped
   * working. `revoke` takes no key: it only takes access away. A refusal names the field and never echoes what was
   * sent.
   */
  interface PluginRequests {
    /** Ordered by name. */
    'credential.list': { input: { pageKey: string | null }; output: Result<{ credentials: Credential[] }> }
    /** `id` is null for a new one. `secretsId` is the draft's `id`, or null when no secret changed. */
    'credential.save': {
      input: { id: string | null; draft: CredentialDraft; secretsId: string | null; pageKey: string }
      output: Result<{ id: string }>
    }
    'credential.delete': { input: { id: string; pageKey: string }; output: Result }
    'credential.answer': { input: { approvalId: string; answer: 'once' | 'session' | 'deny'; pageKey: string }; output: Result }
    /** Ends every session approval. */
    'credential.revoke': { output: Result }
    /** For the credentials of one removed workspace. */
    'credential.leftOver': { input: { workspaceId: string; op: 'keep' | 'delete'; pageKey: string }; output: Result }
  }
}
