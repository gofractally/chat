import { setTimeout as pause } from 'node:timers/promises'
import { inventory } from './inventory.mjs'
import { pack, unpack, pullStream } from './pull.mjs'
import { readFile } from 'node:fs/promises'
import test from 'node:test'
import assert from 'node:assert/strict'
import { judge, bytes, publicId } from './codec.mjs'
import { createHost } from './host.mjs'

const hint = (id) => BigInt('0x' + id.slice(0, 16))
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
      admit: options.admission?.[i] ?? options.admit,
      priority: options.priorities?.[i],
      member: (id) => {
        const j = peers.findIndex((q) => q.id === id)
        if (j >= 0 && Math.abs(j - i) <= 1)
          return { key: peers[j].identity.key, version: 1 }
      },
      policy: () => ({
        ...policy(),
        ...options.policy,
        ...options.policies?.[i],
      }),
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
  inventory.view(bad).get('replies').at(0).get('id')[12] ^= 1
  b.host.receive(a.id, bad)
  await pause(15)
  assert.equal(verification.mock.callCount(), 0)
  assert.equal(b.handle.read(id), undefined)
  a.host.sync(b.id)
  const wrong = ask(a, b, step)
  inventory
    .view(wrong)
    .get('replies')
    .at(0)
    .get('key')
    .set(bytes(b.identity.key))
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
  assert.deepEqual(unpack(ad).offers, [hint(id)])
  b.host.receive(a.id, ad)
  b.host.receive(c.id, ad)
  step()
  assert.equal(b.queue.length, 1)
  assert.deepEqual(unpack(next(b, a)).wants, [hint(id)])
  step(3000)
  assert.deepEqual(unpack(next(b, c)).wants, [hint(id)])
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
  assert.equal(ad.offers[0], hint(events[79].id))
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
  send([hint(a.id)])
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
test('a mismatched channel or a changed final payload is refused', async (t) => {
  const [a, b, , step] = await advance(t)
  const id = await a.handle.publish(Uint8Array.of(11))
  const reply = ask(a, b, step)
  const wrong = reply.slice()
  inventory.view(wrong).get('scope')[0] ^= 1
  assert.equal(b.host.receive(a.id, wrong, b.host.routes(a.id)[0]), false)
  assert.equal(b.host.receive(a.id, reply, 'ff'.repeat(32)), false)
  // PSSZ uses the datagram boundary to delimit the last body.
  const changed = Uint8Array.of(...reply, 0)
  assert.ok(unpack(changed))
  b.host.receive(a.id, changed)
  await pause(15)
  assert.equal(b.handle.read(id), undefined)
  a.host.sync(b.id)
  b.host.receive(a.id, ask(a, b, step))
  await eventually(() => b.handle.read(id))
})

test('invalid, empty or excessive inventory never gets admitted', (t) => {
  const { s, add } = stream(t)
  const e = add(1)
  const frame = pack(s.scope, [hint(e.id)], [e.id], [])
  assert.equal(unpack(frame.subarray(0, -1)), undefined)
  assert.equal(unpack(Uint8Array.of(...frame, 0)), undefined)
  assert.equal(unpack(pack(s.scope, [], [], [])), undefined)
  const overflow = pack(s.scope, [...Array(32).fill(0n), e.id], [], [])
  assert.equal(unpack(overflow), undefined)
  assert.equal(unpack(new Uint8Array(12289)), undefined)
})

test('binary hints and borrowed records preserve offsets, zero and all 64 bits', () => {
  const ids = [0n, 1n, 1n << 63n, (1n << 64n) - 1n, '01'.repeat(16)]
  const e = {
    id: 'ff'.repeat(16),
    key: '03' + '00'.repeat(32),
    line: new Uint8Array(12),
  }
  const packet = pack(new Uint8Array(32), ids, ids, [e])
  const shifted = new Uint8Array(packet.length + 11).subarray(7, -4)
  shifted.set(packet)
  const decoded = unpack(shifted)
  assert.deepEqual(decoded.offers, ids)
  assert.deepEqual(decoded.wants, ids)
  assert.equal(decoded.replies[0].key.buffer, shifted.buffer)
  assert.equal(decoded.replies[0].line.buffer, shifted.buffer)
  assert.equal(decoded.replies[0].hint, ids[3])
  assert.equal(decoded.replies[0].line.length, 12)
})

test('a relay owns the selected record across verification and local ranking', async (t) => {
  const [a, b, c, step] = await advance(t, {
    priorities: [
      null,
      (body) => {
        body.fill(0)
        return () => 10
      },
    ],
  })
  const id = await a.handle.publish(Uint8Array.of(31))
  const packet = Buffer.from(ask(a, b, step))
  b.host.receive(a.id, packet)
  packet.fill(0)
  await eventually(() => b.handle.read(id))
  assert.equal(b.handle.read(id).bytes[0], 31)
  c.host.receive(b.id, ask(b, c, step))
  await eventually(() => c.handle.read(id))
  assert.equal(c.handle.read(id).bytes[0], 31)
})

test('each relay ranks from its own view, with no priority fields on the wire', async (t) => {
  let reverse = false
  const [a, b, c, step] = await advance(t, {
    policy: { every: 1 },
    priorities: [
      (data) => () => -data[0],
      (data) => () => (reverse ? -data[0] : data[0]),
    ],
  })
  const first = await a.handle.publish(Uint8Array.of(1))
  step(1)
  const second = await a.handle.publish(Uint8Array.of(2))
  step()
  const ad = next(a, b)
  assert.deepEqual(unpack(ad).offers, [hint(first), hint(second)])
  b.host.receive(a.id, ad)
  step()
  const request = next(b, a)
  assert.deepEqual(unpack(request).wants, [hint(first), hint(second)])
  a.host.receive(b.id, request)
  step()
  // Simulate two packets spaced past the independent per-author limit.
  const frame = next(a, b)
  const { scope, replies } = unpack(frame)
  assert.deepEqual(
    replies.map((e) => e.id),
    [first, second],
  )
  for (const reply of replies) {
    b.host.receive(a.id, pack(scope, [], [], [reply]))
    await eventually(() => b.handle.read(reply.id))
    step(1)
  }
  step()
  assert.deepEqual(unpack(next(b, c)).offers, [hint(second), hint(first)])
  reverse = true
  b.host.sync(c.id)
  step()
  assert.deepEqual(unpack(next(b, c)).offers, [first, second])
})

test('priority controls overload eviction, reply order and recovery, with recency on bad ranks', (t) => {
  const { out, add, p, step, send } = stream(t)
  const best = add(0)
  best.priority = () => 100n
  for (let i = 1; i <= 65; i++) add(i)
  const last = add(66)
  last.priority = () => {
    throw Error('local error')
  }
  step()
  const ad = out.shift()
  assert.deepEqual(ad.offers.slice(0, 2), [0n, 66n])
  send([], ad.offers.slice().reverse())
  last.priority = () => NaN
  step()
  const r = out.shift().replies
  assert.deepEqual(
    r.slice(0, 2).map((x) => x.hint),
    [0n, 66n],
  )
  p.sync('2')
  step()
  assert.equal(out.shift().offers[0], best.id)
})

test('local score state follows retention, expiry and close', async (t) => {
  const released = []
  const scorer = (data) => {
    const value = data[0]
    const score = () => value
    score.release = () => released.push(value)
    return score
  }
  const [a, , , step] = await advance(t, {
    policy: { keep: 1 },
    priorities: [scorer],
  })
  await a.handle.publish(Uint8Array.of(1))
  step(1000)
  await a.handle.publish(Uint8Array.of(2))
  assert.deepEqual(released, [1])
  step(15000)
  a.host.sweep()
  assert.deepEqual(released, [1, 2])
  await a.handle.publish(Uint8Array.of(3))
  a.host.close()
  assert.deepEqual(released, [1, 2, 3])
})

test('different anchored floors share the route and relay a real worked line', async (t) => {
  const start = async () => ({
    block: 72,
    madeMs: 90000,
    id: new Uint8Array(32).fill(11),
  })
  const [a, b, c, step] = await advance(t, {
    policy: { start },
    policies: [
      { work: 3 },
      { work: 2, adaptive: { max: 4, target: 4 } },
      { work: 1 },
    ],
  })
  assert.deepEqual(a.host.routes(b.id), b.host.routes(a.id))
  assert.deepEqual(b.host.routes(c.id), c.host.routes(b.id))
  let result
  const publish = a.handle.publish(Uint8Array.of(5)).then((id) => (result = id))
  await eventually(() => {
    step(1)
    return !!result
  })
  await publish
  for (const [from, to, bits] of [
    [a, b, 3],
    [b, c, 2],
  ]) {
    step()
    const ad = next(from, to)
    assert.equal(unpack(ad, true).effort, bits)
    assert.equal(unpack(ad), undefined)
    assert.equal(unpack(ad, true).offers.length, 1)
    to.host.receive(from.id, ad)
    step()
    from.host.receive(to.id, next(to, from))
    step()
    const reply = next(from, to)
    assert.equal(unpack(reply, true).replies.length, 1)
    to.host.receive(from.id, reply)
    await eventually(() => to.handle.read(result))
    assert.equal(to.handle.workStatus().bits, bits - 1)
  }
})
test('unresolved anchors, withdrawn publications and invalid adaptive policies fail closed', async (t) => {
  const [a, b] = await line(t, {
    policies: [
      { work: 1, start: async () => undefined },
      {
        work: 1,
        start: () => ({ block: 1, madeMs: Date.now(), id: new Uint8Array(32) }),
      },
    ],
  })
  await assert.rejects(a.handle.publish(Uint8Array.of(1)), /anchor/)
  await assert.rejects(
    b.handle.publish(Uint8Array.of(1), 10000, () => false),
    /cancelled/,
  )
  assert.equal((await b.handle.snapshot()).events.length, 0)
  for (const adaptive of [
    { max: 1, target: 1 },
    { max: 3, target: 0 },
    { max: 9, target: 1 },
    { max: 3, target: 11 },
  ]) {
    await assert.rejects(
      line(t, { policy: { work: 2, start: () => null, adaptive } }),
      /policy/,
    )
  }
})

test('a new local floor keeps the same scope and cannot reset the author quota', async (t) => {
  const policy = {
    work: 1,
    start: () => ({
      block: 1,
      madeMs: Date.now() - 1000,
      id: new Uint8Array(32).fill(9),
    }),
  }
  const [a, b] = await line(t, { policy })
  const routes = a.host.routes(b.id)
  const id = await a.handle.publish(Uint8Array.of(2))
  a.handle.close()
  policy.work = 4
  const handle = await a.host.forApp('paint').open(ref, 'publish')
  assert.deepEqual(a.host.routes(b.id), routes)
  assert.equal(handle.workStatus().bits, 4)
  assert.equal(handle.read(id).bytes[0], 2)
  await assert.rejects(handle.publish(Uint8Array.of(3)), /rate limit/)
})

function exampleAdmission(bytes, { available }) {
  const issuedAt = 100000 + bytes[0] * 1000
  if (bytes[0] === 255 || !available('writer', issuedAt)) return
  return {
    identity: 'writer',
    issuedAt,
    expires: issuedAt + 12000,
    every: 3000,
  }
}
test('a public app payload is scoped, verified at each hop and relayed without a Chat key or signature', async (t) => {
  const calls = [0, 0, 0]
  const [a, b, c, step] = await advance(t, {
    admission: calls.map((_, i) => (data, ctx) => {
      calls[i]++
      const r = exampleAdmission(data, ctx)
      data.fill(255)
      return r
    }),
  })
  const signature = t.mock.method(crypto.subtle, 'verify')
  const payload = Uint8Array.of(0, 2, 3)
  const publication = a.handle.publish(payload)
  payload.fill(5)
  const id = await publication
  assert.equal(a.handle.read(id).local, true)
  for (const [from, to] of [
    [a, b],
    [b, c],
  ]) {
    const frame = ask(from, to, step)
    const reply = unpack(frame, false, true).replies[0]
    assert.equal(reply.key, null)
    assert.deepEqual(reply.line, Uint8Array.of(0, 2, 3))
    assert.equal(unpack(frame), undefined)
    assert.equal(unpack(frame, false, true).replies[0].id, id)
    to.host.receive(from.id, frame)
    frame.fill(0)
    await eventually(() => to.handle.read(id))
    assert.deepEqual(to.handle.read(id), {
      author: 'writer',
      local: false,
      bytes: Uint8Array.of(0, 2, 3),
      expires: 112000,
    })
  }
  assert.deepEqual(calls, [1, 1, 1])
  assert.equal(signature.mock.callCount(), 0)
  step(12000)
  assert.equal(c.handle.read(id), undefined)
})
test('app rejection, altered content IDs, replay and concurrent decisions cannot spend a second author quota', async (t) => {
  const [a, b, , step] = await advance(t, { admit: exampleAdmission })
  await assert.rejects(a.handle.publish(Uint8Array.of(255)))
  const p = await a.handle.publish(Uint8Array.of(0, 5))
  const data = ask(a, b, step)
  data[data.length - 1] ^= 1
  b.host.receive(a.id, data)
  await pause(10)
  assert.equal(b.handle.read(p), undefined)
  const settled = await Promise.allSettled([
    b.handle.publish(Uint8Array.of(0, 5)),
    b.handle.publish(Uint8Array.of(0, 6)),
  ])
  assert.equal(settled.filter((x) => x.status === 'fulfilled').length, 1)
  step(1600)
  await assert.rejects(b.handle.publish(Uint8Array.of(2, 4)), /rate limit/)
  step(1500)
  await assert.rejects(b.handle.publish(Uint8Array.of(0, 9)))
  await b.handle.publish(Uint8Array.of(3, 7))
  assert.equal((await b.handle.snapshot()).events.length, 2)
})
test('application format is isolated from other scopes, incomplete policies and cancelled async work', async (t) => {
  const [a, b] = await line(t, { admission: [exampleAdmission] })
  assert.notDeepEqual(a.host.routes(b.id), b.host.routes(a.id))
  await assert.rejects(
    line(t, {
      admit: exampleAdmission,
      policy: { work: 1, start: () => null },
    }),
    /cannot use signed-line work/,
  )
  for (const answer of [
    { every: 1 },
    { identity: '' },
    { expires: 119000 },
    { issuedAt: 999999 },
    { expires: 99000 },
  ]) {
    const [x] = await line(t, {
      admit: async () => ({
        identity: 'w',
        issuedAt: 100000,
        expires: 114000,
        ...answer,
      }),
      now: () => 100000,
    })
    await assert.rejects(x.handle.publish(Uint8Array.of(1)))
  }
  let current = true
  const [y] = await line(t, {
    now: () => 100000,
    admit: async (d, c) => {
      current = false
      return exampleAdmission(d, c)
    },
  })
  await assert.rejects(y.handle.publish(Uint8Array.of(1), 10000, () => current))
  assert.equal((await y.handle.snapshot()).events.length, 0)
})
