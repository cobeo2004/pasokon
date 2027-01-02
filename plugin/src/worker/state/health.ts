// The setup checks and health.state, as pure state transitions with the clock passed in.

import type { HealthCheck, Snapshot } from '../../protocol.ts'
import type { DoctorChecks } from '../sidecar/doctor.ts'

export type SidecarState =
  | { kind: 'checking' }
  | { kind: 'ok' }
  | { kind: 'missing' }
  | { kind: 'wrong'; detail: string }
  | { kind: 'failed'; detail: string }

export type PathState = 'checking' | 'ok' | 'failed'

export const MISSING_DETAIL =
  'The pasokon service is not installed. In the pasokon repository, run this command.'
export const MISSING_FIX = 'cargo install --locked --path crates/pasokon'
export const WRONG_DETAIL =
  'The pasokon service is the wrong version. This plugin needs version 0.1.0. In the pasokon repository, run this command.'
export const UPDATE_DETAIL =
  'A new pasokon program is installed. Restart the service to use it. Agents and people working now are interrupted for a moment.'
export const RESTART_LABEL = 'Restart service'
export const PATH_FAILED_DETAIL = "Agents can't find the pasokon command in their terminals."
export const SIDECAR_STOPPED_DETAIL = 'The pasokon service stopped.'
export const SIDECAR_NOT_STARTED_DETAIL = 'The pasokon service did not start.'
export const DOCKER_BLOCK_MS = 12_000

export type HealthRecord = {
  sidecar: SidecarState
  path: PathState
  updateReady: boolean
  doctor: DoctorChecks | null
  run: number | null
  seenSnapshotInRun: boolean
  goodSnapshotInRun: boolean
  dockerError: string | null
  dockerSince: number | null
  everOk: boolean
  rechecking: boolean
  recheckingFromBlocked: boolean
  state: 'ok' | 'checking' | 'blocked'
  checks: HealthCheck[]
}

export type HealthEvent =
  | { type: 'sidecar'; sidecar: SidecarState }
  | { type: 'path'; path: PathState }
  | { type: 'update'; ready: boolean }
  | { type: 'doctor'; doctor: DoctorChecks | null }
  | { type: 'daemonReady'; run: number }
  | { type: 'snapshot'; backendError: string | null }
  | { type: 'daemonLost' }
  | { type: 'recheckStart' }
  | { type: 'recheckEnd' }
  | { type: 'tick' }

const check = (id: HealthCheck['id'], title: string, status: HealthCheck['status'],
  detail = '', fix: HealthCheck['fix'] = null): HealthCheck =>
  ({ id, title, status, detail, fix, progress: null })

function sidecarCheck(record: HealthRecord): HealthCheck {
  if (record.sidecar.kind === 'ok' && record.updateReady) {
    return check('sidecar', 'pasokon sidecar', 'failed', UPDATE_DETAIL,
      { kind: 'action', label: RESTART_LABEL })
  }
  const state = record.sidecar
  switch (state.kind) {
    case 'checking':
      return check('sidecar', 'pasokon sidecar', 'checking')
    case 'ok':
      return check('sidecar', 'pasokon sidecar', 'ok')
    case 'missing':
      return check('sidecar', 'pasokon sidecar', 'failed', MISSING_DETAIL,
        { kind: 'command', command: MISSING_FIX })
    case 'wrong':
      return check('sidecar', 'pasokon sidecar', 'failed', WRONG_DETAIL,
        { kind: 'command', command: MISSING_FIX })
    case 'failed':
      return check('sidecar', 'pasokon sidecar', 'failed', state.detail)
  }
}

function pathCheck(path: PathState): HealthCheck {
  if (path === 'checking') return check('path', 'pasokon on PATH', 'checking')
  if (path === 'ok') return check('path', 'pasokon on PATH', 'ok')
  return check('path', 'pasokon on PATH', 'failed', PATH_FAILED_DETAIL)
}

function dockerCheck(record: HealthRecord): HealthCheck {
  if (!record.seenSnapshotInRun) return check('docker', 'Docker', 'checking')
  if (record.dockerError !== null) return check('docker', 'Docker', 'failed', record.dockerError)
  return check('docker', 'Docker', 'ok')
}

function doctorChecks(record: HealthRecord): HealthCheck[] {
  if (!record.doctor || record.dockerError !== null) return []
  const rows: HealthCheck[] = []
  const { memory, image } = record.doctor
  if (memory.status !== 'skipped') rows.push(check('memory', 'Docker memory', memory.status, memory.detail))
  if (image.status !== 'skipped') {
    const command = image.command
    rows.push(check('image', 'Desktop image', image.status, image.detail,
      command === null ? null : { kind: 'command', command }))
  }
  return rows
}

function settle(record: HealthRecord, now: number): HealthRecord {
  const checks: HealthCheck[] = [
    check('orca', 'Orca', 'ok'),
    sidecarCheck(record),
    dockerCheck(record),
    ...doctorChecks(record),
    pathCheck(record.path)
  ]
  const sidecarBad = record.sidecar.kind === 'missing' || record.sidecar.kind === 'wrong' || record.sidecar.kind === 'failed'
  const dockerBlocked =
    record.seenSnapshotInRun &&
    record.dockerError !== null &&
    (!record.goodSnapshotInRun ||
      (record.dockerSince !== null && now - record.dockerSince >= DOCKER_BLOCK_MS))
  let state: HealthRecord['state']
  if (record.rechecking && record.recheckingFromBlocked) {
    state = 'checking'
  } else if (sidecarBad) {
    state = 'blocked'
  } else if (record.sidecar.kind === 'checking') {
    state = record.everOk ? 'blocked' : 'checking'
  } else if (!record.seenSnapshotInRun) {
    state = 'checking'
  } else if (dockerBlocked) {
    state = 'blocked'
  } else {
    state = 'ok'
  }
  return {
    ...record,
    state,
    checks,
    everOk: record.everOk || state === 'ok'
  }
}

export function initialHealth(now: number): HealthRecord {
  return settle({
    sidecar: { kind: 'checking' }, path: 'checking', updateReady: false, doctor: null,
    run: null, seenSnapshotInRun: false, goodSnapshotInRun: false, dockerError: null,
    dockerSince: null, everOk: false, rechecking: false, recheckingFromBlocked: false,
    state: 'checking', checks: []
  }, now)
}

export function applyHealth(record: HealthRecord, event: HealthEvent, now: number): HealthRecord {
  switch (event.type) {
    case 'sidecar':
      return settle({ ...record, sidecar: event.sidecar }, now)
    case 'path':
      return settle({ ...record, path: event.path }, now)
    case 'update':
      return settle({ ...record, updateReady: event.ready }, now)
    case 'doctor':
      return settle({ ...record, doctor: record.dockerError === null ? event.doctor : null }, now)
    case 'daemonReady':
      return settle({ ...record, sidecar: { kind: 'ok' }, updateReady: false, doctor: null,
        run: event.run, seenSnapshotInRun: false, goodSnapshotInRun: false,
        dockerError: null, dockerSince: null }, now)
    case 'snapshot': {
      let seen = true
      let good = record.goodSnapshotInRun
      let dockerError = record.dockerError
      let dockerSince = record.dockerSince
      if (event.backendError === null) {
        good = true
        dockerError = null
        dockerSince = null
      } else {
        if (dockerError === null) dockerSince = now
        dockerError = event.backendError
      }
      return settle({ ...record, seenSnapshotInRun: seen, goodSnapshotInRun: good,
        dockerError, dockerSince, doctor: event.backendError === null ? record.doctor : null }, now)
    }
    case 'daemonLost':
      return settle({ ...record, sidecar: { kind: 'failed', detail: SIDECAR_STOPPED_DETAIL } }, now)
    case 'recheckStart':
      return settle({ ...record, rechecking: true, recheckingFromBlocked: record.state === 'blocked' }, now)
    case 'recheckEnd':
      return settle({ ...record, rechecking: false, recheckingFromBlocked: false }, now)
    case 'tick':
      return settle(record, now)
  }
}

export function healthOf(record: HealthRecord): Snapshot['health'] {
  return { state: record.state, checks: record.checks }
}

/** When a Docker failure that has not blocked yet will reach 12 s, if one is ticking. */
export function healthDeadline(record: HealthRecord): number | null {
  if (!record.goodSnapshotInRun || record.dockerError === null || record.dockerSince === null) {
    return null
  }
  if (record.state === 'blocked') return null
  return record.dockerSince + DOCKER_BLOCK_MS
}
