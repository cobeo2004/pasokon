import { assert, test } from 'orca/testing'
import { parseDoctorLine } from './doctor.ts'

const row = (status = 'ok', detail = '', command: string | null = null) => ({
  id: 'memory',
  title: 'Docker memory',
  status,
  detail,
  command
})

test('parseDoctorLine accepts both checks and validates every field', () => {
  const image = {
    id: 'image',
    title: 'Desktop image',
    status: 'optional_missing',
    detail: 'Not downloaded yet.',
    command: 'docker pull ghcr.io/trycua/linux:24.04@sha256:abc_1-2'
  }
  const parsed = parseDoctorLine(JSON.stringify({ ok: true, checks: [row(), image] }))
  assert.deepEqual(parsed, {
    memory: { status: 'ok', detail: '', command: null },
    image: {
      status: 'optional_missing',
      detail: 'Not downloaded yet.',
      command: image.command
    }
  })
  assert.ok(
    parseDoctorLine(
      JSON.stringify({
        ok: false,
        checks: [row('skipped', 'Docker has to run first.'), image]
      })
    )
  )
})

test('parseDoctorLine rejects shape, status, detail and command problems', () => {
  const image = {
    id: 'image',
    title: 'Desktop image',
    status: 'ok',
    detail: '',
    command: null
  }
  const line = (memory: unknown, img: unknown = image) =>
    JSON.stringify({ ok: true, checks: [memory, img] })
  assert.equal(parseDoctorLine('not json'), null)
  assert.equal(parseDoctorLine(''), null)
  assert.equal(parseDoctorLine(JSON.stringify({ ok: true, checks: [row()] })), null)
  assert.equal(parseDoctorLine(line(row('weird'))), null)
  assert.equal(parseDoctorLine(line(row('ok', 'x'.repeat(301)))), null)
  assert.equal(parseDoctorLine(line(row('ok', 'bad\nline'))), null)
  assert.equal(parseDoctorLine(line(row('ok', 'bad\u0007'))), null)
  assert.equal(parseDoctorLine(line(row('ok', '', 'docker pull x'))), null)
  assert.equal(parseDoctorLine(line(row(), { ...image, command: 'rm -rf /' })), null)
  assert.equal(parseDoctorLine(line(row(), { ...image, command: 'docker pull ' + 'a'.repeat(201) })), null)
  assert.equal(parseDoctorLine(line(row(), { ...image, command: undefined })), null)
  assert.ok(parseDoctorLine(line(row('ok', 'x'.repeat(300)))))
  assert.ok(parseDoctorLine(line(row(), { ...image, status: 'failed', command: 'docker pull img' })))
})
