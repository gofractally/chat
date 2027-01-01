import { readFile } from 'node:fs/promises'
import assert from 'node:assert/strict'
import test from 'node:test'
import { createHost } from './host.mjs'
const module = await WebAssembly.compile(
  await readFile(new URL('judge.wasm', import.meta.url)),
)
const ref = {
  room: 'commons',
  protocolOwner: 'org',
  protocolName: 'drawing',
  major: 1,
}
const settings = {
  revision: 1,
  ttl: 30,
  keep: 24,
  every: 1000,
  perSecond: 100,
  maxBytes: 200,
}
const body = Uint8Array.of(1, 0, 255)
async function room() {
  const roster = {},
    posts = [],
    members = {}
  let t = 100000,
    authorized = true
  for (const id of ['1', '2', '3']) {
    const host = await createHost({
      module,
      actor: id,
      chain: 'demo',
      now: () => t,
      member: (key) => roster[key],
      grant: (app, _, access) =>
        authorized &&
        (app === 'writer' || (app === 'reader' && access === 'read')),
      policy: (r) =>
        r.protocolName === 'unknown'
          ? null
          : { ...settings, work: r.protocolName === 'gated' },
      send: (peer, data, except) =>
        posts.push({ from: id, peer, data, except }),
    })
    roster[id] = { version: 1, key: host.key }
    members[id] = host
  }
  return {
    hosts: Object.values(members),
    roster,
    posts,
    advance: (ms) => (t += ms),
    settings,
    revoke: () => (authorized = false),
  }
}
const writer = (host, s = ref) => host.forApp('writer').open(s, 'publish')
const reader = (host, s = ref) => host.forApp('reader').open(s)
test('two apps, independent protocols, membership and caller grants', async () => {
  const {
    hosts: [a, b],
    roster,
    posts,
    revoke,
  } = await room()
  const other = { ...ref, protocolName: 'poll' }
  const wa = await writer(a),
    wa2 = await writer(a),
    rb = await reader(b),
    poll = await writer(a, other),
    otherB = await reader(b, other)
  await assert.rejects(a.forApp('reader').open(ref, 'publish'))
  await assert.rejects(writer(a, { ...ref, protocolName: 'gated' }))
  await assert.rejects(writer(a, { ...ref, protocolName: 'unknown' }))
  await assert.rejects(rb.publish(body))
  const id = await wa.publish(body)
  await assert.rejects(wa2.publish(body))
  await poll.publish(body)
  const first = posts[0].data
  assert.ok(await b.receive('1', first))
  assert.ok(!(await b.receive('1', first)))
  const bad = first.slice()
  bad.set(posts[1].data.slice(1, 33), 1)
  assert.ok(!(await b.receive('1', bad)))
  assert.equal((await otherB.snapshot()).events.length, 0)
  assert.ok(await b.receive('1', posts[1].data))
  const e = (await rb.snapshot()).events[0]
  assert.equal(e.id, id)
  e.bytes.fill(0)
  assert.deepEqual((await rb.snapshot()).events[0].bytes, body)
  roster['1'].banned = true
  b.sweep()
  assert.equal((await rb.snapshot()).events.length, 0)
  await assert.rejects(wa.snapshot())
  revoke()
  await assert.rejects(rb.snapshot())
})
test('convergence after reverse arrival, bounded repair, replay, expiry', async () => {
  const {
    hosts: [a, b, c],
    posts,
    advance,
  } = await room()
  const writers = await Promise.all([a, b, c].map((h) => writer(h)))
  await writers[0].publish(body, 4000)
  await writers[1].publish(body, 4000)
  const [x, y] = posts
  for (const [h, pair] of [
    [a, [x, y]],
    [b, [y, x]],
  ])
    for (const m of pair) await h.receive(m.from, m.data)
  assert.deepEqual(
    (await writers[0].snapshot()).events,
    (await writers[1].snapshot()).events,
  )
  c.sync('1')
  const ask = posts.at(-1)
  assert.ok(await a.receive('3', ask.data))
  const answers = posts.slice(-2)
  for (const m of answers.reverse()) assert.ok(await c.receive('1', m.data))
  assert.deepEqual(
    (await writers[2].snapshot()).events,
    (await writers[0].snapshot()).events,
  )
  assert.ok(!(await b.receive('1', answers[0].data)))
  advance(4000)
  assert.equal((await writers[2].snapshot()).events.length, 0)
  assert.ok(!(await c.receive('1', answers[0].data)))
})
test('bad data never consumes the honest author quota or crosses rooms', async () => {
  const {
    hosts: [a, b],
    posts,
  } = await room()
  const pub = await writer(a)
  const sub = await reader(b)
  const diff = await reader(b, { ...ref, room: 'other' })
  await pub.publish(body)
  const line = posts[0].data
  for (const n of [0, 44, 45, line.length - 1])
    assert.ok(!(await b.receive('1', line.slice(0, n))))
  assert.ok(!(await b.receive('1', new Uint8Array(2561))))
  const edited = line.slice()
  edited[edited.length - 1] ^= 1
  assert.ok(!(await b.receive('1', edited)))
  assert.ok(await b.receive('1', line))
  assert.equal((await diff.snapshot()).events.length, 0)
  assert.equal((await sub.snapshot()).events.length, 1)
})

test('membership generation invalidates retained messages and a recreated room closes stale handles', async () => {
  const {
    hosts: [a, b],
    roster,
    posts,
    settings,
  } = await room()
  const source = await writer(a),
    dest = await reader(b)
  await source.publish(body)
  assert.ok(await b.receive('1', posts[0].data))
  roster['1'].version++
  assert.equal((await dest.snapshot()).events.length, 0)
  settings.incarnation = 'second'
  try {
    assert.deepEqual(a.routes('2'), [])
    await assert.rejects(source.publish(body), /Closed/)
    await assert.rejects(dest.snapshot(), /Closed/)
    assert.equal((await (await reader(b)).snapshot()).events.length, 0)
  } finally {
    delete settings.incarnation
  }
})

test('admission rechecks membership and expiry while native verification is pending', async () => {
  const {
    hosts: [a, b],
    posts,
    roster,
    advance,
  } = await room()
  const tx = await writer(a),
    rx = await reader(b)
  await tx.publish(body, 4000)
  const frame = posts[0].data
  const first = b.receive('1', frame)
  roster['1'].banned = true
  assert.equal(await first, false)
  roster['1'].banned = false
  const next = b.receive('1', frame)
  advance(4000)
  assert.equal(await next, false)
  assert.deepEqual((await rx.snapshot()).events, [])
})
test('a delayed verification commits at most one copy and honors channel closure', async () => {
  const {
    hosts: [a, b, c],
    posts,
  } = await room()
  const tx = await writer(a),
    rx = await reader(b),
    removed = await reader(c)
  await tx.publish(body, 4000)
  const frame = posts[0].data
  const pending = c.receive('1', frame)
  removed.close()
  assert.equal(await pending, false)
  const outcomes = await Promise.all(
    Array.from({ length: 4 }, () => b.receive('1', frame)),
  )
  assert.equal(outcomes.filter(Boolean).length, 1)
  assert.equal((await rx.snapshot()).events.length, 1)
})
