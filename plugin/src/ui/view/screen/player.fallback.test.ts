import { assert, test } from 'orca/testing'
import { settle } from '../../testing/fake-clock.ts'
import { delta, jpeg, key, rig } from '../../testing/player-rig.ts'

test('hardware failing before its first picture is retried in software', () => {
  const r = rig()
  r.player.push(key(1))
  r.decoder().fail()
  assert.deepEqual(r.events, ['needKey'])
  r.player.push(key(2))
  assert.equal(r.decoder().config.hardwareAcceleration, 'no-preference')
  const shown = r.decoder().output()
  r.web.paint()
  assert.deepEqual(r.web.drawn, [shown])
  r.player.push(key(3, 2))
  assert.equal(r.decoder().config.hardwareAcceleration, 'no-preference', 'hardware is not tried again')
})

test('software failing too switches to JPEG for the life of the player', async () => {
  const r = rig()
  r.player.push(key(1))
  r.decoder().fail()
  r.player.push(key(2))
  r.decoder().fail()
  assert.deepEqual(r.events, ['needKey', 'jpegOnly'])
  assert.deepEqual(await r.player.codecs(), ['jpeg'])
  r.player.stop()
  r.player.push(key(3, 2))
  assert.equal(r.web.decoders.length, 2)
})

test('a later software decoder that fails before a first picture goes to JPEG too', () => {
  const r = rig()
  r.player.push(key(1))
  r.decoder().fail() // hardware
  r.player.push(key(2))
  r.decoder().output()
  r.player.push(key(3, 2))
  r.decoder().fail()
  assert.ok(r.events.includes('jpegOnly'))
})

test('a later error rebuilds from the next key frame', () => {
  const r = rig()
  r.player.push(key(1))
  r.decoder().output()
  r.decoder().fail()
  r.player.push(delta(2))
  assert.equal(r.web.decoders.length, 1)
  r.player.push(key(3))
  assert.equal(r.web.decoders.length, 2)
  assert.equal(r.decoder().config.hardwareAcceleration, 'prefer-hardware')
})

test('three failures in 30 s switch to JPEG', async () => {
  const r = rig()
  for (let i = 0; i < 3; i++) {
    assert.ok(!r.events.includes('jpegOnly'))
    r.player.push(key(i))
    r.decoder().output()
    r.decoder().fail()
    await r.clock.advance(14_000)
  }
  assert.ok(r.events.includes('jpegOnly'))
  assert.deepEqual(await r.player.codecs(), ['jpeg'])
})

test('failures spread further apart than 30 s do not', async () => {
  const r = rig()
  for (let i = 0; i < 5; i++) {
    r.player.push(key(i))
    r.decoder().output()
    r.decoder().fail()
    await r.clock.advance(16_000)
  }
  assert.ok(!r.events.includes('jpegOnly'))
})

test('a decoder that refuses its first chunk counts as a failure', () => {
  const r = rig()
  r.web.FakeDecoder.prototype.decode = () => {
    throw new Error('refused')
  }
  r.player.push(key(1))
  r.player.push(key(2))
  assert.deepEqual(r.events, ['needKey', 'jpegOnly'])
})

test('a JPEG is drawn, and an older one that finishes late is not', async () => {
  const r = rig()
  r.player.push(jpeg(1))
  r.player.push(jpeg(2))
  const newer = r.web.bitmap(1)
  await settle()
  const older = r.web.bitmap(0)
  await settle()
  r.web.paint()
  assert.deepEqual(r.web.drawn, [newer])
  assert.deepEqual([newer.closes, older.closes], [1, 1])
})

test('after JPEG, H.264 starts again from a key frame', () => {
  const r = rig()
  r.player.push(key(1))
  r.player.push(jpeg(2))
  r.player.push(delta(3))
  assert.equal(r.decoder().chunks.length, 1)
  assert.deepEqual(r.events, ['needKey'])
})

test('a JPEG the browser cannot read is passed over', async () => {
  const r = rig({ createImageBitmap: () => Promise.reject(new Error('bad picture')) })
  r.player.push(jpeg(1))
  await settle()
  assert.deepEqual(r.events, [])
})
