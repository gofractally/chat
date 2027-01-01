import { setTimeout as pause } from 'node:timers/promises'
import { pack, unpack, pullStream } from './pull.mjs'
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
async function advance(t, options = {}) {
  let clock = 100000
  t.mock.timers.enable({ apis: ['setTimeout'] })
  const peers = await line(t, { ...options, now: () => clock })
  for (const [i, p] of peers.entries())
    for (const [j, q] of peers.entries())
      if (Math.abs(i - j) === 1) p.host.sync(q.id)
  const step = (ms = 180) => {
    clock += ms
    t.mock.timers.tick(ms)
  }
  return [...peers, step]
}
async function eventually(check) {
  for (let i = 0; i < 100; ++i) {
    if (check()) return
    await pause(2)
  }
  assert.fail('no verification result')
}
function next(p, to) {
  const index = p.queue.findIndex((x) => x.to === to.id)
  assert.ok(index >= 0, 'missing outbound packet')
  return p.queue.splice(index, 1)[0].frame
}
function ask(a, b, step) {
  step()
  const ad = next(a, b)
  assert.equal(unpack(ad).replies.length, 0)
  b.host.receive(a.id, ad)
  step()
  const request = next(b, a)
  a.host.receive(b.id, request)
  step()
  return next(a, b)
}

test('a public relay transfers the signed line only after a request and preserves the original key', async (t) => {
  const [a, b, c, step] = await advance(t)
  const id = await a.handle.publish(Uint8Array.of(21))
  const f = ask(a, b, step)
  const verification = t.mock.method(crypto.subtle, 'verify')
  assert.equal(c.host.receive(a.id, f), false)
  c.host.receive(b.id, f) // an adjacent but unsolicited body
  assert.equal(verification.mock.callCount(), 0)
  b.host.receive(a.id, f)
  await eventually(() => b.handle.read(id))
  assert.equal(verification.mock.callCount(), 1)
  const hop = ask(b, c, step)
  assert.equal(a.queue.length, 0)
  c.host.receive(b.id, hop)
  c.host.receive(b.id, hop)
  await eventually(() => c.handle.read(id))
  assert.equal(verification.mock.callCount(), 2)
  const { events } = await c.handle.snapshot()
  assert.equal(events.length, 1)
  assert.equal(events[0].id, id)
  assert.equal(events[0].author, a.id)
})
test('full ID mismatch is refused before crypto and invalid signatures do not consume the ID', async (t) => {
  const [a, b, , step] = await advance(t)
  const id = await a.handle.publish(Uint8Array.of(23))
  const f = ask(a, b, step)
  const verification = t.mock.method(crypto.subtle, 'verify')
  const bad = f.slice()
  bad[38 + 2 + 12] ^= 1
  b.host.receive(a.id, bad)
  await pause(15)
  assert.equal(verification.mock.callCount(), 0)
  assert.equal(b.handle.read(id), undefined)
  a.host.sync(b.id)
  const wrong = ask(a, b, step)
  wrong.set(bytes(b.identity.key), 38 + 2 + 16)
  b.host.receive(a.id, wrong)
  await pause(15)
  assert.equal(b.handle.read(id), undefined)
  a.host.sync(b.id)
  b.host.receive(a.id, ask(a, b, step))
  await eventually(() => b.handle.read(id))
})
test('two suppliers advertise one 64-bit hint, one receives a request, then the alternate takes over', async (t) => {
  const [a, b, c, step] = await advance(t)
  const id = await a.handle.publish(Uint8Array.of(33))
  step()
  const ad = next(a, b)
  assert.equal(ad.length, 46)
  assert.deepEqual(unpack(ad).offers, [id.slice(0, 16)])
  b.host.receive(a.id, ad)
  b.host.receive(c.id, ad)
  step()
  assert.equal(b.queue.length, 1)
  assert.deepEqual(unpack(next(b, a)).wants, [id.slice(0, 16)])
  step(3000)
  assert.deepEqual(unpack(next(b, c)).wants, [id.slice(0, 16)])
})
test('expiring streams relay old but useful lines and refuse signatures, reads and repair at the reserve', async (t) => {
  const [a, b, c, step] = await advance(t, {
    policy: { ttl: 60, minRemainingMs: 3000 },
  })
  const id = await a.handle.publish(Uint8Array.of(17))
  step(29500)
  const f = ask(a, b, step)
  b.host.receive(a.id, f)
  await eventually(() => b.handle.read(id))
  assert.equal(b.handle.read(id).bytes[0], 17)
  const late = ask(b, c, step)
  const verification = t.mock.method(crypto.subtle, 'verify')
  step(57000 - 29500 - 6 * 180)
  assert.equal(b.handle.read(id), undefined)
  c.host.receive(b.id, late)
  await pause(10)
  assert.equal(verification.mock.callCount(), 0)
  assert.equal((await b.handle.snapshot()).events.length, 0)
  b.queue.length = 0
  b.host.sync(c.id)
  step()
  assert.equal(b.queue.length, 0)
})
test('an ordinary channel recovers missed inventory after a late join and checks access on reads', async (t) => {
  const [a, b, , step] = await advance(t)
  a.host.disconnect(b.id)
  const id = await a.handle.publish(Uint8Array.of(8))
  step(5000)
  assert.equal(a.queue.length, 0)
  a.host.sync(b.id)
  b.host.receive(a.id, ask(a, b, step))
  await eventually(() => b.handle.read(id))
  const e = b.handle.read(id)
  e.bytes[0] = 123
  assert.equal(b.handle.read(id).bytes[0], 8)
  b.handle.close()
  assert.throws(() => b.handle.read(id), /Closed/)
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

function stream(t) {
  t.mock.timers.enable({ apis: ['setTimeout'] })
  let now = 0
  const out = []
  const s = {
    events: new Map(),
    seen: new Map(),
    scope: new Uint8Array(32),
    pending: 0,
    p: { perSecond: 100 },
    ingress: new Map(),
    drops: { queue: 0, backpressure: 0 },
  }
  const admit = t.mock.fn(async () => true)
  const p = pullStream(s, {
    now: () => now,
    allowed: () => true,
    admit,
    send: (peer, packet) => {
      out.push(unpack(packet))
      return 1
    },
  })
  const step = (n = 160) => {
    now += n
    t.mock.timers.tick(n)
  }
  p.sync('2')
  function add(
    i,
    expires = 20000,
    id = i.toString(16).padStart(16, '0') + 'a'.repeat(16),
  ) {
    const e = {
      at: i,
      id,
      expires,
      tick: 0,
      key: '02' + 'a'.repeat(64),
      line: new Uint8Array(100),
    }
    s.events.set(id, e)
    s.seen.set(id, expires)
    p.learned(e)
    return e
  }
  t.after(() => p.close())
  const send = (ads = [], wants = [], lines = []) =>
    p.receive('2', pack(s.scope, ads, wants, lines))
  return { out, s, add, p, send, step, admit }
}
test('outbound pressure keeps the newest 64 entries, serves newest requests first and skips expired bodies', (t) => {
  const { out, s, add, p, send, step } = stream(t)
  p.flow('2', false)
  const events = Array.from({ length: 80 }, (_, i) =>
    add(i, i === 78 ? 450 : 20000),
  )
  step()
  assert.equal(out.length, 0)
  assert.equal(s.drops.queue, 16)
  p.flow('2', true)
  step()
  const ad = out.shift()
  assert.equal(ad.offers.length, 32)
  assert.equal(ad.offers[0], events[79].id.slice(0, 16))
  send([], ad.offers.reverse())
  step()
  const reply = out.shift().replies
  assert.equal(reply.length, 16)
  assert.equal(reply[0].id, events[79].id)
  assert.equal(reply[1].id, events[77].id)
  assert.ok(!reply.some((e) => e.id === events[78].id))
  p.detach('2')
  step()
  assert.equal(out.length, 0)
})
test('a full-ID repair can recover a conflicting short hint and rejects an unrequested suffix', async (t) => {
  const { out, add, p, send, step, admit } = stream(t)
  const a = add(1)
  const b = { ...a, id: a.id.slice(0, 16) + 'b'.repeat(16) }
  step()
  out.length = 0
  send([a.id.slice(0, 16)])
  step()
  assert.equal(out.length, 0)
  send([b.id])
  step()
  assert.deepEqual(out.shift().wants, [b.id])
  send([], [], [{ ...a, id: a.id.slice(0, 16) + 'c'.repeat(16) }])
  assert.equal(admit.mock.callCount(), 0)
  send([], [], [b])
  assert.equal(admit.mock.callCount(), 1)
  add(2, 20000, b.id)
  p.sync('2')
  step()
  assert.ok(out.flatMap((v) => v.offers).every((id) => id.length === 32))
})
test('disconnect after requesting a line promotes a second advertising peer', async (t) => {
  const [a, b, c, step] = await advance(t)
  await a.handle.publish(Uint8Array.of(29))
  step()
  const f = next(a, b)
  b.host.receive(a.id, f)
  b.host.receive(c.id, f)
  step()
  assert.ok(next(b, a))
  b.host.disconnect(a.id)
  step()
  assert.equal(unpack(next(b, c)).wants.length, 1)
})
test('a partial, trailing, empty or excessive packet never gets admitted', (t) => {
  const { s, add } = stream(t)
  const e = add(1)
  const frame = pack(s.scope, [e.id.slice(0, 16)], [e.id], [e])
  for (let i = 0; i < frame.length; i++)
    assert.equal(unpack(frame.subarray(0, i)), undefined)
  assert.equal(unpack(new Uint8Array([...frame, 0])), undefined)
  assert.equal(unpack(pack(s.scope, [], [], [])), undefined)
  const overflow = frame.slice()
  overflow[33] = 33
  assert.equal(unpack(overflow), undefined)
  assert.equal(unpack(new Uint8Array(12289)), undefined)
})
