import test from 'node:test'
import assert from 'node:assert/strict'
import { neighbors, serviceStream } from './public.mjs'

test('a room chooses mutually agreed connected links, independent of join order', () => {
  for (const n of [1, 2, 3, 4, 7, 16, 100, 500, 512]) {
    const ids = Array.from({ length: n }, (_, i) => String((i + 1) * 13))
    const links = new Map(ids.map((id) => [id, neighbors(ids, id)]))
    const seen = new Set([ids[0]])
    for (const id of seen) {
      const edges = links.get(id)
      assert.ok(edges.length <= 8)
      assert.equal(edges.includes(id), false)
      assert.deepEqual(edges, neighbors([...ids].reverse(), id))
      for (const next of edges) {
        assert.ok(links.get(next).includes(id))
        seen.add(next)
      }
    }
    assert.equal(seen.size, n)
    assert.deepEqual(neighbors(ids, '0'), [])
  }
})

test('a local subscription only accepts replies from Home for its id', (t) => {
  const sent = [],
    received = [],
    errors = []
  const parent = {
    postMessage(m, origin) {
      sent.push([m, origin])
    },
  }
  const events = new EventTarget()
  for (const [key, value] of Object.entries({
    window: events,
    location: { origin: 'https://paint.example.test:8080' },
    parent,
  })) {
    const saved = Object.getOwnPropertyDescriptor(globalThis, key)
    Object.defineProperty(globalThis, key, { value, configurable: true })
    t.after(() =>
      saved
        ? Object.defineProperty(globalThis, key, saved)
        : delete globalThis[key],
    )
  }
  const stream = serviceStream(
    'brush',
    (v) => received.push(v),
    (e) => errors.push(e),
  )
  const data = new Uint8Array([42])
  stream.open(data)
  const [{ id }, origin] = sent[0]
  assert.equal(origin, 'https://home.example.test:8080')
  assert.deepEqual(sent[0][0], {
    dock: 1,
    type: 'service-stream',
    service: 'brush',
    op: 'open',
    id,
    data,
  })
  const reply = (source, origin, fields = {}) =>
    events.dispatchEvent(
      Object.assign(new Event('message'), {
        source,
        origin,
        data: { id, dock: 1, type: 'service-data', data, ...fields },
      }),
    )
  reply({}, origin)
  reply(parent, 'https://other.example.test')
  reply(parent, origin, { id: 'other' })
  reply(parent, origin, { data: 'wrong' })
  assert.equal(received.length, 0)
  reply(parent, origin)
  stream.write(data)
  reply(parent, origin, { type: 'service-end', reason: 'disabled' })
  stream.close()
  reply(parent, origin)
  stream.write(data)
  assert.deepEqual(received, [data])
  assert.equal(errors.length, 1)
  assert.deepEqual(
    sent.map(([v]) => v.op),
    ['open', 'write', 'close'],
  )
})
