import { WebSocket } from 'ws'
import { codecs } from './ws-codec.cjs'
import http from 'node:http'
import { randomBytes } from 'node:crypto'
import fs from 'node:fs'
import { performance } from 'node:perf_hooks'
import { setTimeout as sleep } from 'node:timers/promises'
const { introCodec, join, signal, roster } = codecs
const sockets = process.argv.slice(2, 5)
const domains = (process.env.QA_HOSTS || 'pitnet,pithub,pitwest').split(',')
const dir = process.env.QA_USERS || 'users'
const members = [],
  failed = [],
  received = new Set()
let countIn = 0,
  countOut = 0,
  bytesIn = 0,
  bytesOut = 0,
  initial = 0,
  deltas = 0,
  signals = 0,
  dup = 0
function query(node, service, path, auth) {
  return new Promise((resolve, reject) => {
    const headers = { Host: service + '.' + domains[node] + '.localhost' }
    if (auth) headers.Authorization = auth.replace(/^bearer /i, 'Bearer ')
    const req = http.request(
      {
        socketPath: sockets[node],
        path,
        method: auth ? 'POST' : 'GET',
        headers,
      },
      (res) => {
        let data = ''
        res.on('data', (b) => (data += b))
        res.on('end', () =>
          res.statusCode === 200
            ? resolve({ body: JSON.parse(data), head: res.headers })
            : reject(Error(service + ' HTTP ' + res.statusCode)),
        )
      },
    )
    req.on('error', () => reject(Error('test endpoint unavailable')))
    req.end()
  })
}
async function client(n, node) {
  const auth = fs.readFileSync(dir + '/' + n + '.auth', 'utf8').trim()
  const {
    body: { ticket },
  } = await query(node, 'x-intro', '/ticket', auth)
  const sock = new WebSocket(
    'ws+unix:' +
      sockets[node] +
      ':/socket?ticket=' +
      encodeURIComponent(ticket),
    { headers: { Host: 'x-intro.' + domains[node] + '.localhost' } },
  )
  const c = {
    sock,
    n,
    node,
    ids: new Set(),
    requests: 0,
    connected: false,
    own: 0n,
    key: new Uint8Array([2, ...randomBytes(32)]),
  }
  members[n] = c
  c.send = (kind, data) => {
    const msg = introCodec.pack({
      send: {
        id: ++c.requests,
        to: 'roomlink',
        app,
        kind,
        instance: '0000000000000001',
        data,
      },
    })
    sock.send(msg)
    countOut++
    bytesOut += msg.length
  }
  sock.on('error', () => failed.push('socket ' + n))
  sock.on('close', () => {
    c.closed = true
  })
  sock.on('message', (raw) => {
    try {
      bytesIn += raw.length
      countIn++
      const v = introCodec.unpack(new Uint8Array(raw))
      if (v.type === 'hello') {
        c.name = v.account
        c.connected = true
        c.send(240, join.encodeChecked({ room, key: c.key }))
      } else if (v.type === 'result') {
        if (v.status !== 'accepted') failed.push(n + ': ' + v.status)
      } else {
        if (v.kind !== 243 || v.app !== app || v.from !== 'roomlink')
          throw Error('stream routing')
        const event = roster.decode(v.data)
        if (event.id !== 0n) {
          initial++
          c.ids.clear()
          c.own = event.id
        } else if (event.left.length || event.members.length) deltas++
        for (const id of event.left) c.ids.delete(id)
        for (const m of event.members) c.ids.add(m.id)
        for (const s of event.inbox) {
          const i = Number(s.attempt)
          if (!c.ids.has(s.peer) || i % 1000 !== c.n)
            failed.push('wrong recipient')
          if (received.has(i)) dup++
          received.add(i)
        }
      }
    } catch (e) {
      failed.push(e.message.slice(0, 80))
    }
  })
  return c
}
// Uses the real Home and psio codecs. No polling of discovery state.
// The optional /channels observer samples heads and link counters only.
const app = process.env.QA_APP || 'chatbench'
const room = process.env.QA_ROOM || 'load-test'
const total = Number(process.env.SESSIONS || 500)
const seconds = Number(process.env.SECONDS_PER_PHASE || 32)
const reverse = process.env.MAJORITY_AT_PRODUCER === '1'
if (
  !Number.isInteger(total) ||
  total < 5 ||
  total > 512 ||
  sockets.length !== 3 ||
  domains.length !== 3
)
  throw Error(
    'expected three local sockets and 5..512 test sessions',
  )
const boundary = Math.ceil(total * 0.8)
const site = (i) => (i < boundary !== reverse ? 2 : 0)
const start = performance.now()
const now = () => performance.now() - start
const report = (event, data) =>
  console.log(JSON.stringify({ event, ms: Math.round(now()), ...data }))
const stats = (xs) => {
  const a = [...xs].sort((x, y) => x - y)
  return [
    a[Math.floor(a.length / 2)],
    a[Math.ceil(a.length * 0.95) - 1],
    a.at(-1),
  ].map((x) => Math.round(x * 100) / 100)
}
const counters = () => ({
  countIn,
  countOut,
  bytesIn,
  bytesOut,
  initial,
  deltas,
  signals,
  read: received.size,
  dup,
  errors: failed.length,
})
const subtract = (after, before) =>
  Object.fromEntries(Object.keys(after).map((k) => [k, after[k] - before[k]]))
const rosterStats = () => ({
  sessions: members.filter((c) => c.connected && !c.closed).length,
  accounts: new Set(members.map((c) => c.name)).size,
  snapshots: members.filter((c) => c.own).length,
  full: members.filter((c) => c.ids.size === total && c.ids.has(c.own)).length,
  sizes: stats(members.map((c) => c.ids.size)),
  errors: failed.length,
  sample: failed.slice(0, 2),
})
async function phase(name, span, work = async () => {}) {
  const before = counters()
  const heads = [new Map(), new Map(), new Map()],
    links = [{}, {}, {}]
  const go = now(),
    end = go + span
  async function monitor(n) {
    while (now() < end) {
      const { body, head } = await query(n, 'x-peers', '/channels')
      const at = now()
      if (body.length !== (n === 1 ? 2 : 1)) throw Error('topology changed')
      const h = Number(head['psibase-block'])
      if (!heads[n].has(h))
        heads[n].set(h, { id: head['psibase-block-id'], at })
      for (const row of body) {
        const cur = {
          rx: Number(row.rx),
          tx: Number(row.tx),
          dropped: Number(row.dropped),
          txDropped: Number(row.txDropped),
        }
        const prev = (links[n][row.socket] ??= { start: cur })
        prev.delta = subtract(cur, prev.start)
      }
      await sleep(20)
    }
  }
  await Promise.all([monitor(0), monitor(1), monitor(2), work(go)])
  const common = Array.from(heads[0].keys()).filter((h) =>
    heads.every((a) => a.has(h)),
  )
  const bad = common.filter(
    (h) => new Set(heads.map((x) => x.get(h).id)).size !== 1,
  )
  const lag = heads.map((a) =>
    stats(common.slice(1).map((h) => a.get(h).at - heads[0].get(h).at)),
  )
  const last = common.at(-1)
  report(name, {
    seconds: span / 1000,
    first: common[0],
    last,
    gaps: last - common[0] + 1 - common.length,
    bad,
    lag,
    links: links.map((n) => Object.values(n).map((x) => x.delta)),
    frames: subtract(counters(), before),
    rosters: members.length ? rosterStats() : undefined,
  })
  if (common.length < 2 || bad.length || last - common[0] + 1 !== common.length)
    throw Error('block divergence or missing heads')
}
async function main() {
  if (seconds) await phase('quiet', seconds * 1000)
  const begin = now()
  for (let i = 0; i < total; i += 5) {
    await Promise.all(
      Array.from({ length: Math.min(5, total - i) }, (_, j) =>
        client(i + j, site(i + j)),
      ),
    )
    await sleep(65)
  }
  let next = 0
  while (now() - begin < 45000 && rosterStats().full !== total) {
    if (next++ % 50 === 0) report('joining', rosterStats())
    await sleep(100)
  }
  report('joined', {
    ...rosterStats(),
    ...counters(),
    joinMs: Math.round(now() - begin),
    majority: domains[site(0)],
  })
  if (
    rosterStats().full !== total ||
    initial !== total ||
    new Set(members.map((c) => c.name)).size !== total ||
    !members.every((c) => members.every((t) => c.ids.has(t.own)))
  )
    throw Error('roster incomplete')
  if (seconds) {
    await phase('idle', seconds * 1000)
    await phase('signaling', seconds * 1000, async (go) => {
      const duration = seconds * 1000 - 8000
      for (let i = 0; i < duration / 100; i++) {
        await sleep(Math.max(0, go + 4000 + i * 100 - now()))
        const a = members[i % boundary],
          b = members[boundary + (i % (total - boundary))]
        for (const [from, to] of [
          [a, b],
          [b, a],
        ]) {
          signals++
          from.send(
            241,
            signal.encodeChecked({
              peer: to.own,
              attempt: BigInt(signals * 1000 + to.n),
              answer: from === b,
              description: 'v=0\r\n' + 'x'.repeat(1995),
            }),
          )
        }
      }
    })
  }
  const gone = members.at(-1)
  gone.sock.close()
  const started = now()
  while (
    members.slice(0, -1).some((c) => c.ids.has(gone.own)) &&
    now() - started < 12000
  )
    await sleep(20)
  report('disconnect', {
    removed: members.filter((c) => !c.ids.has(gone.own)).length,
    delay: Math.round(now() - started),
    ...counters(),
  })
  if (
    members.slice(0, -1).some((c) => c.closed || c.ids.size !== total - 1) ||
    failed.length ||
    received.size !== signals ||
    dup ||
    members.slice(0, -1).some((c) => c.ids.has(gone.own))
  )
    throw Error('incomplete delivery')
}
try {
  await main()
} catch (e) {
  console.error(e.message.slice(0, 110))
  process.exitCode = 1
} finally {
  for (const c of members) if (c && !c.closed) c.sock.close()
  setTimeout(() => {
    for (const c of members) if (c && !c.closed) c.sock.terminate()
  }, 3000).unref()
}
