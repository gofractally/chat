import { readFile } from 'node:fs/promises'
import test from 'node:test'
import assert from 'node:assert/strict'
import { judge, hash } from './codec.mjs'
const module = await WebAssembly.compile(
  await readFile(new URL('judge.wasm', import.meta.url)),
)
test('two isolated Chat signers enforce author, channel, policy, parents and expiry', async () => {
  const a = await judge(module),
    b = await judge(module)
  const s = await hash('A'),
    other = await hash('B')
  const body = new Uint8Array([17, 0, 34, 255])
  const line = a.sign(s, 1, 2, 10000, 0, 3, [], body)
  const member = { key: a.key, version: 2 }
  const check = (scope = s, m = member, at = 10000, p = {}, data = line) =>
    b.check(scope, 1, m, at, { every: 1000, ttl: 20, ...p }, 0, false, data)
  const first = check()
  assert.deepEqual(first.bytes, body)
  assert.equal(check(other), null)
  assert.equal(check(s, { ...member, key: b.key }), null)
  assert.equal(check(s, { ...member, banned: true }), null)
  assert.equal(check(s, { ...member, version: 1 }), null)
  assert.equal(check(s, member, 13000), null)
  assert.equal(check(s, member, 10000, { adminsOnly: true }), null)
  const child = a.sign(s, 1, 2, 10001, 0, 3, [first.id], body)
  assert.deepEqual(check(s, member, 10001, {}, child).parents, [first.id])
  line[line.length - 1] ^= 1
  assert.equal(check(), null)
})

test('a new core rate bucket still respects the stricter live spacing of a channel', async () => {
  const a = await judge(module),
    s = await hash('live'),
    body = Uint8Array.of(2)
  const line = a.sign(s, 1, 2, 10000, 0, 3, [], body)
  const read = (at, history) =>
    a.check(
      s,
      1,
      { key: a.key, version: 2 },
      at,
      { ttl: 5, every: 1000 },
      11000,
      history,
      line,
    )
  assert.equal(read(10999, false), null)
  assert.equal(read(11000, false).rate, 12000)
  assert.deepEqual(read(10999, true).bytes, body)
})
