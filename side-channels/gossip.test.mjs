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
async function line(t) {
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
      policy,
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
