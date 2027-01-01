import test from 'node:test'
import assert from 'node:assert/strict'
import { neighbors } from './public.mjs'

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
