import test from 'node:test'
import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import http from 'node:http'
import https from 'node:https'
import { mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { join } from 'node:path'
import { once } from 'node:events'
import { setTimeout as sleep } from 'node:timers/promises'
import { federate, peerOrigin } from './federate.mjs'

test('seeds are fixed HTTPS origins', () => {
  assert.equal(peerOrigin('https://room.example/'), 'https://room.example')
  for (const bad of [
    'http://test',
    'https://me@room.example',
    'https://test/other',
    'https://test/?query',
    'file:///socket',
  ])
    assert.throws(() => peerOrigin(bad))
})

const type = 'application/x-chat-link-v1'
test('one outgoing TLS link moves binary frames in both directions and isolates local credentials', async (t) => {
  const tmp = mkdtempSync('/tmp/chat-test-')
  t.after(() => rmSync(tmp, { recursive: true, force: true }))
  const cert = join(tmp, 'test.pem'),
    key = join(tmp, 'test.key')
  execFileSync(
    'openssl',
    [
      'req',
      '-x509',
      '-newkey',
      'rsa:2048',
      '-nodes',
      '-keyout',
      key,
      '-out',
      cert,
      '-days',
      '1',
      '-subj',
      '/CN=localhost',
      '-addext',
      'subjectAltName=IP:127.0.0.1',
    ],
    { stdio: 'ignore' },
  )
  const tls = { ca: cert, cert, key }
  const frames = []
  async function mock(host, byte) {
    const server = http.createServer(async (req, res) => {
      const chunks = []
      for await (const part of req) chunks.push(part)
      const buf = Buffer.concat(chunks)
      frames.push({
        host,
        headers: req.headers,
        url: req.url,
        id: buf.subarray(0, 32),
        data: buf.subarray(32),
      })
      res
        .writeHead(200, { 'Content-Type': type, 'Content-Length': 3 })
        .end(Buffer.from([0, 255, byte]))
    })
    const socket = join(tmp, host)
    server.listen(socket)
    await once(server, 'listening')
    t.after(() => {
      server.close()
      server.closeAllConnections()
    })
    return { ...tls, host, socket }
  }
  const a = await mock('a.example', 1),
    b = await mock('b.example', 2)
  const hub = federate({ ...a, listen: { port: 0 } }, () => {})
  t.after(hub.close)
  await once(hub.server, 'listening')
  const port = hub.server.address().port
  // A server-trusting HTTPS client with no client certificate has no access.
  await assert.rejects(
    new Promise((resolve, reject) => {
      https
        .get(
          {
            hostname: '127.0.0.1',
            port,
            ca: readFileSync(cert),
            path: '/chat/link/v1',
          },
          (res) => {
            res.resume()
            resolve()
          },
        )
        .on('error', reject)
    }),
  )
  assert.equal(frames.length, 0)
  const leaf = federate(
    { ...b, peers: ['https://127.0.0.1:' + port] },
    () => {},
  )
  t.after(leaf.close)
  for (let i = 0; i < 60 && frames.length < 4; i++) await sleep(50)
  assert.ok(frames.length >= 4)
  assert.equal(frames[0].data.length, 0)
  assert.deepEqual(frames[1].data, Buffer.from([0, 255, 2]))
  assert.deepEqual(frames[2].data, Buffer.from([0, 255, 1]))
  assert.deepEqual(frames[0].id, frames[2].id)
  assert.notDeepEqual(frames[1].id, frames[0].id)
  for (const { headers, host, url } of frames) {
    assert.equal(headers.host, 'roomlink.' + host)
    assert.equal(headers.authorization, undefined)
    assert.equal(url, '/link')
  }
})

test(
  'installed RoomLink rejects malformed and foreign-chain frames',
  {
    skip: !process.env.ROOMLINK_TEST_SOCKET,
  },
  async () => {
    function call(body, extra = {}) {
      return new Promise((resolve, reject) => {
        const req = http.request(
          {
            socketPath: process.env.ROOMLINK_TEST_SOCKET,
            method: 'POST',
            path: '/link',
            headers: {
              Host: 'roomlink.' + process.env.ROOMLINK_TEST_HOST,
              'Content-Type': type,
              ...extra,
            },
          },
          async (res) => {
            const chunks = []
            for await (const c of res) chunks.push(c)
            resolve([res.statusCode, Buffer.concat(chunks)])
          },
        )
        req.on('error', reject)
        req.end(body)
      })
    }
    const link = Buffer.alloc(32, 45)
    assert.equal((await call(link, { Origin: 'https://example.org' }))[0], 403)
    assert.equal((await call(link.subarray(0, 31)))[0], 400)
    const [status, frame] = await call(link)
    assert.equal(status, 200)
    // The first fixed field after the four-byte PSSZ body size is the chain ID.
    frame[4] ^= 1
    assert.equal((await call(Buffer.concat([link, frame])))[0], 409)
  },
)
