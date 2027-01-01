import { readFile } from 'node:fs/promises'
import test from 'node:test'
import assert from 'node:assert/strict'
import { judge, bytes, publicId } from './codec.mjs'
import { createHost } from './host.mjs'

const module = await WebAssembly.compile(
  await readFile(new URL('judge.wasm', import.meta.url)),
)
const ref = {
  room: 'test',
  protocolOwner: 'paint',
  protocolName: 'ink',
  major: 1,
}
const policy = () => ({
  revision: 1,
  ttl: 15,
  keep: 16,
  every: 1000,
  perSecond: 10,
  maxBytes: 32,
})
async function line(t, options = {}) {
  const peers = []
  for (let i = 0; i < 3; i++) {
    const identity = await judge(module)
    const id = await publicId(bytes(identity.key))
    peers.push({ identity, id, queue: [] })
  }
  for (const [i, p] of peers.entries()) {
    const host = await createHost({
      actor: p.id,
      chain: 'demo',
      identity: p.identity,
      openGossip: true,
      member: (id) => {
        const j = peers.findIndex((q) => q.id === id)
        if (j >= 0 && Math.abs(j - i) <= 1)
          return { key: peers[j].identity.key, version: 1 }
      },
      policy: () => ({ ...policy(), ...options.policy }),
      now: options.now,
      grant: () => true,
      send: (to, frame, except) => p.queue.push({ to, frame, except }),
    })
    p.host = host
    p.handle = await host.forApp('paint').open(ref, 'publish')
    t.after(() => host.close())
  }
  return peers
}
test('a relayed signed line needs only the adjacent peer and the original key', async (t) => {
  const [a, b, c] = await line(t)
  const id = await a.handle.publish(Uint8Array.of(21))
  const f = a.queue.shift().frame
  assert.equal(await c.host.receive(a.id, f), false)
  assert.equal(await b.host.receive(a.id, f), true)
  const hop = b.queue.shift()
  assert.equal(hop.except, a.id)
  const wrong = hop.frame.slice()
  wrong.set(bytes(b.identity.key), 33)
  assert.equal(await c.host.receive(b.id, wrong), false)
  assert.equal(await c.host.receive(b.id, hop.frame), true)
  assert.equal(await c.host.receive(b.id, hop.frame), false)
  const { events } = await c.handle.snapshot()
  assert.equal(events.length, 1)
  assert.equal(events[0].id, id)
  assert.equal(events[0].author, a.id)
})
test('inventory asks only for missing ids, verifies replies and suppresses duplicates', async (t) => {
  const [a, b, c] = await line(t)
  const id = await a.handle.publish(Uint8Array.of(23))
  await b.host.receive(a.id, a.queue.shift().frame)
  b.queue.length = 0 // loss before the next inventory
  b.host.sync(c.id)
  const ad = b.queue.shift().frame
  assert.equal(await c.host.receive(b.id, ad), true)
  const want = c.queue.shift().frame
  assert.equal(await b.host.receive(c.id, want), true)
  const repair = b.queue.shift().frame
  const bad = repair.slice()
  bad[38] ^= 1
  assert.equal(await c.host.receive(b.id, bad), false)
  assert.equal(await c.host.receive(b.id, repair), true)
  assert.equal(await c.host.receive(b.id, ad), false)
  assert.equal(c.queue.length, 0)
  assert.deepEqual(
    (await c.handle.snapshot()).events.map((e) => e.id),
    [id],
  )
})

test('short-lived channels decline late frames before WebCrypto, and never repair expired bodies', async (t) => {
  let time = 100000
  const [a, b, c] = await line(t, {
    now: () => time,
    policy: { ttl: 60, minRemainingMs: 3000 },
  })
  const id = await a.handle.publish(Uint8Array.of(17))
  const live = a.queue.shift().frame
  time += 30000
  assert.equal(await b.host.receive(a.id, live), true)
  assert.equal(b.handle.read(id).bytes[0], 17)
  b.queue.length = 0
  const verification = t.mock.method(crypto.subtle, 'verify')
  assert.equal(await b.host.receive(a.id, live), false)
  assert.equal(verification.mock.callCount(), 0)
  time += 26999
  assert.ok(b.handle.read(id))
  time++
  assert.equal(b.handle.read(id), undefined)
  assert.equal(await c.host.receive(b.id, live), false)
  assert.equal(verification.mock.callCount(), 0)
  assert.equal(c.handle.drops().stale, 1)
  b.host.sync(c.id)
  assert.equal(b.queue.length, 0)
  assert.equal((await b.handle.snapshot()).events.length, 0)
})
test('idle ephemeral streams notify subscribers when retained lines expire', async (t) => {
  let clock = 100000
  const [a] = await line(t, {
    now: () => clock,
    policy: { minRemainingMs: 14900 },
  })
  const id = await a.handle.publish(Uint8Array.of(30))
  assert.ok(a.handle.read(id))
  const notifications = []
  a.handle.subscribe((reason, line) => notifications.push([reason, line]))
  clock += 100
  await new Promise((resolve) => setTimeout(resolve, 180))
  assert.deepEqual(notifications, [['changed', undefined]])
  assert.equal(a.handle.read(id), undefined)
})
test('ordinary streams keep eligible history and discard invalid permissions on incremental reads', async (t) => {
  let time = 100000
  const [a, b] = await line(t, { now: () => time })
  const id = await a.handle.publish(Uint8Array.of(8))
  time += 5000
  assert.equal(await b.host.receive(a.id, a.queue.shift().frame), true)
  const e = b.handle.read(id)
  assert.equal(e.bytes[0], 8)
  e.bytes[0] = 123
  assert.equal(b.handle.read(id).bytes[0], 8)
  b.handle.close()
  assert.throws(() => b.handle.read(id), /Closed/)
})
