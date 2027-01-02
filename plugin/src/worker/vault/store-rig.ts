// A worker over a memory-backed orca.secrets that can fail or hang at the n-th call.

import { startWorker, until, type Rig, type StartOptions } from '../testing/rig.ts'
import { PAGE_KEY_SECRET } from '../../protocol.ts'
import { isRecord } from '../requests/input.ts'
import { isGuarded } from '../requests/page-guard.ts'

export type SecretsCall = {
  method: 'get' | 'set' | 'delete' | 'protection'
  key?: string
  value?: string
}

export type Fault = {
  at: number
  method?: SecretsCall['method']
  key?: string
  mode: 'throw' | 'hang'
  /** The Error text a throw carries; never passed on by the worker. */
  message?: string
  /** A hung call that changed the store anyway, as a write that ran out of time but landed. */
  land?: boolean
}

export class MemorySecrets {
  readonly map = new Map<string, string>()
  readonly calls: SecretsCall[] = []
  fault: Fault | null = null
  /** True while a hung store call is waiting. */
  hanging = false
  private hangResolve: (() => void) | null = null
  private seen = 0
  /** Called after a completed call, before its answer; may stop the rig synchronously. */
  afterCall: ((call: SecretsCall) => void) | null = null

  constructor(initial: Record<string, string> = {}) {
    for (const [key, value] of Object.entries(initial)) this.map.set(key, value)
  }

  arm(fault: Fault | null): void {
    this.fault = fault
    this.seen = 0
    this.hanging = false
    this.hangResolve = null
  }

  snapshot(): Record<string, string> {
    return Object.fromEntries([...this.map.entries()].sort(([a], [b]) => (a < b ? -1 : a > b ? 1 : 0)))
  }

  begin(method: SecretsCall['method'], key?: string, value?: string): { call: SecretsCall; fault: Fault | null } {
    const call: SecretsCall = { method, ...(key !== undefined ? { key } : {}), ...(value !== undefined ? { value } : {}) }
    this.calls.push(call)
    // Orca's own limit for one value.
    if (value !== undefined && value.length > 65_536) throw new Error('value is too long')
    let hit: Fault | null = null
    if (
      this.fault !== null &&
      (this.fault.method === undefined || this.fault.method === method) &&
      (this.fault.key === undefined || this.fault.key === key)
    ) {
      this.seen += 1
      if (this.seen === this.fault.at) hit = this.fault
    }
    if (hit !== null && hit.mode === 'throw') throw new Error(hit.message ?? 'store refused')
    return { call, fault: hit }
  }

  done(call: SecretsCall): void {
    this.afterCall?.(call)
  }

  hang(): Promise<never> {
    return new Promise<never>((resolve) => {
      this.hangResolve = () => resolve(undefined as never)
    })
  }

  /** Lets a hung host call finish after its time limit has passed. */
  releaseHang(): void {
    const resolve = this.hangResolve
    this.hangResolve = null
    this.hanging = false
    resolve?.()
  }
}

const paramsKey = (params: unknown): string => {
  if (isRecord(params) && typeof params.key === 'string') return params.key
  return ''
}

const paramsValue = (params: unknown): string => {
  if (isRecord(params) && typeof params.value === 'string') return params.value
  return ''
}

export type StoreRig = {
  rig: Rig
  clock: Rig['clock']
  secrets: MemorySecrets
  request(name: string, input?: unknown): Promise<unknown>
  key(): string | null
  stop(): Promise<void>
}

export async function startStoreWorker(options: StartOptions & {
  secretsInitial?: Record<string, string>
  protectionStatus?: 'os-keyring' | 'unavailable'
  waitVault?: boolean
  fault?: Fault
} = {}): Promise<StoreRig> {
  const secrets = new MemorySecrets(options.secretsInitial)
  if (options.fault !== undefined) secrets.arm(options.fault)
  const protectionStatus = options.protectionStatus ?? 'os-keyring'
  const handlers: Record<string, (params: unknown) => Promise<unknown>> = {
    'secrets.get': async (params: unknown) => {
      const key = paramsKey(params)
      const { call, fault } = secrets.begin('get', key)
      const found = secrets.map.get(key) ?? null
      if (fault?.mode === 'hang') {
        secrets.hanging = true
        await secrets.hang()
      }
      secrets.done(call)
      return { value: found }
    },
    'secrets.set': async (params: unknown) => {
      const key = paramsKey(params)
      const value = paramsValue(params)
      const { call, fault } = secrets.begin('set', key, value)
      if (fault?.mode === 'hang' && fault.land !== true) {
        secrets.hanging = true
        await secrets.hang()
        return { ok: true }
      }
      secrets.map.set(key, value)
      if (fault?.mode === 'hang') {
        secrets.hanging = true
        await secrets.hang()
        return { ok: true }
      }
      secrets.done(call)
      return { ok: true }
    },
    'secrets.delete': async (params: unknown) => {
      const key = paramsKey(params)
      const { call, fault } = secrets.begin('delete', key)
      if (fault?.mode === 'hang' && fault.land !== true) {
        secrets.hanging = true
        await secrets.hang()
        return { ok: true }
      }
      secrets.map.delete(key)
      if (fault?.mode === 'hang') {
        secrets.hanging = true
        await secrets.hang()
        return { ok: true }
      }
      secrets.done(call)
      return { ok: true }
    },
    'secrets.protection': async () => {
      const { call, fault } = secrets.begin('protection')
      if (fault?.mode === 'hang') {
        secrets.hanging = true
        await secrets.hang()
      }
      secrets.done(call)
      return { status: protectionStatus }
    }
  }

  const rig = await startWorker({
    ...options,
    keyed: false,
    hostResults: {
      ...options.hostResults,
      'secrets.get': handlers['secrets.get'],
      'secrets.set': handlers['secrets.set'],
      'secrets.delete': handlers['secrets.delete'],
      'secrets.protection': handlers['secrets.protection']
    }
  })
  const key = (): string | null => secrets.map.get(PAGE_KEY_SECRET) ?? null
  const request = (name: string, input?: unknown): Promise<unknown> => {
    const pageKey = key()
    const send = rig.worker.request as unknown as (n: string, i?: unknown) => Promise<unknown>
    const add = isGuarded(name) && isRecord(input) && !('pageKey' in input) && pageKey !== null
    return send(name, add ? { ...input, pageKey } : input)
  }
  if (options.waitVault !== false) {
    await until(
      () => rig.worker.request('state.get'),
      (snapshot) => snapshot.vault !== null && snapshot.vault.state !== 'starting'
    )
    if (protectionStatus === 'os-keyring') {
      for (let i = 0; i < 2000 && key() === null; i++) {
        await new Promise<void>((resolve) => setImmediate(resolve))
      }
    }
  }
  return {
    rig,
    clock: rig.clock,
    secrets,
    request,
    key,
    stop: async () => {
      await rig.stop()
    }
  }
}
