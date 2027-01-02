// The six credential requests: input shapes, then a call into the vault.

import type { PluginRequests } from 'orca'
import type { Result } from '../../protocol.ts'
import { done, errorText, fail } from '../../ui/core/result.ts'
import { notReady } from '../daemon/errors.ts'
import type { VaultService } from '../vault/vault.ts'
import { NEEDS_SECRETS_MESSAGE } from './page-guard.ts'
import { invalid, isRecord } from './input.ts'

type Output<K extends keyof PluginRequests> = PluginRequests[K]['output']

const HEX_ID = /^[0-9a-f]{32}$/

const isHexId = (value: unknown): value is string =>
  typeof value === 'string' && HEX_ID.test(value)

const exact = (raw: unknown, keys: readonly string[]): raw is Record<string, unknown> =>
  isRecord(raw) &&
  Object.keys(raw).length === keys.length &&
  keys.every((key) => Object.hasOwn(raw, key))

const stateFailure = (vault: VaultService): Result<never> | null => {
  const state = vault.status()
  if (state === 'starting') return { ok: false, error: notReady() }
  if (state === 'unavailable') return fail('not_supported', NEEDS_SECRETS_MESSAGE)
  return null
}

export function createVaultRequests(vault: VaultService) {
  async function list(raw: unknown): Promise<Output<'credential.list'>> {
    const refused = stateFailure(vault)
    if (refused !== null) return refused
    if (!exact(raw, ['pageKey']) || (raw.pageKey !== null && typeof raw.pageKey !== 'string')) {
      return invalid()
    }
    return vault.list()
  }

  async function save(raw: unknown): Promise<Output<'credential.save'>> {
    const refused = stateFailure(vault)
    if (refused !== null) return refused
    if (!exact(raw, ['id', 'draft', 'secretsId', 'pageKey'])) return invalid()
    if (!(raw.id === null || isHexId(raw.id))) return invalid()
    if (!(raw.secretsId === null || isHexId(raw.secretsId))) return invalid()
    if (typeof raw.pageKey !== 'string') return invalid()
    return vault.save({ id: raw.id, draft: raw.draft, secretsId: raw.secretsId })
  }

  async function remove(raw: unknown): Promise<Output<'credential.delete'>> {
    const refused = stateFailure(vault)
    if (refused !== null) return refused
    if (!exact(raw, ['id', 'pageKey'])) return invalid()
    if (!isHexId(raw.id)) return invalid()
    if (typeof raw.pageKey !== 'string') return invalid()
    return vault.delete(raw.id)
  }

  async function answer(raw: unknown): Promise<Output<'credential.answer'>> {
    if (!exact(raw, ['approvalId', 'answer', 'pageKey'])) return invalid()
    if (!isHexId(raw.approvalId)) return invalid()
    if (raw.answer !== 'once' && raw.answer !== 'session' && raw.answer !== 'deny') return invalid()
    if (typeof raw.pageKey !== 'string') return invalid()
    return fail('approval_ended', errorText('approval_ended'))
  }

  async function revoke(): Promise<Output<'credential.revoke'>> {
    return done(null)
  }

  async function leftOver(raw: unknown): Promise<Output<'credential.leftOver'>> {
    const refused = stateFailure(vault)
    if (refused !== null) return refused
    if (!exact(raw, ['workspaceId', 'op', 'pageKey'])) return invalid()
    if (typeof raw.workspaceId !== 'string' || raw.workspaceId.length === 0) return invalid()
    if (raw.op !== 'keep' && raw.op !== 'delete') return invalid()
    if (typeof raw.pageKey !== 'string') return invalid()
    return vault.leftOver(raw.workspaceId, raw.op)
  }

  return { list, save, delete: remove, answer, revoke, leftOver }
}
