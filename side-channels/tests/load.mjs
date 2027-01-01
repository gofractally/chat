import { chromium } from 'playwright'
import { WebSocket } from 'ws'
import { codecs } from './ws-codec.cjs'
import http from 'node:http'
import { randomBytes } from 'node:crypto'
import fs from 'node:fs'
import { performance } from 'node:perf_hooks'
import { setTimeout as sleep } from 'node:timers/promises'
const { introCodec } = codecs
const sockets = process.argv.slice(2, 5)
const domains = (process.env.QA_HOSTS || 'pitnet,pithub,pitwest').split(',')
const dir = process.env.QA_USERS || 'users'
const total = Number(process.env.SESSIONS || 500)
const seconds = Number(process.env.SECONDS_PER_PHASE || 32)
const external = Number(process.env.OBSERVE_SECONDS || 0)
const room = process.env.QA_ROOM || 'm-2-12'
const majority = process.env.PRODUCER_MAJORITY === '1' ? 0 : 2
const site = (i) => (i % 10 < 8 ? majority : i % 10 === 8 ? 1 : 2 - majority)
const members = [],
  failed = [],
  browsers = [],
  pages = []
let chain,
  stopping = false
if (
  !Number.isInteger(total) ||
  total < 10 ||
  total > 500 ||
  sockets.length !== 3
)
  throw Error(
    'Expected 10..500 sessions, producer, relay and follower Unix socket paths',
  )
let countIn = 0,
  countOut = 0,
  bytesIn = 0,
  bytesOut = 0,
  signals = 0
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
  const page = pages[n % pages.length]
  const c = { sock, n, node, page, requests: 0 }
  members[n] = c
  c.send = (kind, data) => {
    const raw = introCodec.pack({
      send: {
        id: ++c.requests,
        to: 'roomlink',
        app: 'pit',
        kind,
        instance: '0000000000000001',
        data,
      },
    })
    sock.send(raw)
    countOut++
    bytesOut += raw.length
    if (kind === 241) signals++
  }
  sock.on('error', () => failed.push('socket ' + n))
  sock.on('close', () => {
    if (!stopping) failed.push('early closure ' + n)
  })
  let delivery = Promise.resolve()
  sock.on('message', (raw) => {
    try {
      countIn++
      bytesIn += raw.length
      const v = introCodec.unpack(new Uint8Array(raw))
      if (v.type === 'hello') {
        c.name = v.account
        delivery = delivery.then(() =>
          page.evaluate((o) => window.qa.start(o), { i: n, chain, room }),
        )
      } else if (v.type === 'result') {
        if (v.status !== 'accepted') failed.push(n + ' ' + v.status)
      } else {
        if (v.kind !== 243 || v.app !== 'pit' || v.from !== 'roomlink')
          throw Error('delivery routing')
        const data = Buffer.from(v.data).toString('hex')
        delivery = delivery.then(() =>
          page.evaluate(([i, d]) => window.qa.deliver(i, d), [n, data]),
        )
      }
      delivery = delivery.catch(() => {
        if (!stopping) failed.push('page delivery ' + n)
      })
    } catch {
      failed.push('invalid packet ' + n)
    }
  })
}
const base = 'http://127.0.0.1:4791/'
async function launch() {
  const groups = Math.ceil(total / 25)
  for (let i = 0; i < groups; i++) {
    if (i % 2 === 0)
      browsers.push(
        await chromium.launch({
          channel: 'chrome',
          headless: true,
          args: [
            '--disable-background-timer-throttling',
            '--disable-renderer-backgrounding',
          ],
        }),
      )
    const p = await browsers.at(-1).newPage()
    pages.push(p)
    p.on('pageerror', (e) => failed.push(e.message.slice(0, 100)))
    await p.route('**/*', (r) => {
      const url = r.request().url()
      if (url === base)
        return r.fulfill({
          contentType: 'text/html',
          body: '<body><script src="/page.js"></script></body>',
        })
      for (const f of ['page.js', 'judge.wasm'])
        if (url === base + f)
          return r.fulfill({
            path: f,
            contentType: f.endsWith('wasm')
              ? 'application/wasm'
              : 'application/javascript',
          })
      return r.abort()
    })
    await p.exposeFunction('toIntro', (i, kind, h) => {
      const c = members[i]
      if (!stopping && c?.page === p) c.send(kind, Buffer.from(h, 'hex'))
    })
    await p.goto(base)
  }
}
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
  signals,
  errors: failed.length,
})
const subtract = (after, before) =>
  Object.fromEntries(Object.keys(after).map((k) => [k, after[k] - before[k]]))
async function graph() {
  const rows = await Promise.all(
    pages.map((p) => p.evaluate(() => window.qa.stats())),
  )
  const peers = rows.flatMap((p) => p.peers)
  const ids = new Map(peers.filter((s) => s.id).map((s) => [s.id, s]))
  const seen = new Set(ids.size ? [ids.keys().next().value] : [])
  let edges = 0,
    cross = 0,
    missing = 0
  for (const id of seen) {
    const peer = ids.get(id)
    for (const next of peer.links) {
      const other = ids.get(next)
      if (!other || !other.links.includes(id)) {
        missing++
        continue
      }
      seen.add(next)
      if (id < next) {
        edges++
        if (site(peer.i) !== site(other.i)) cross++
      }
    }
  }
  const frames = {}
  for (const r of rows)
    for (const [k, v] of Object.entries(r.frames))
      frames[k] = (frames[k] || 0) + v
  return {
    peers: peers.length,
    identities: ids.size,
    webcrypto: peers.filter((p) => p.verifier === 'webcrypto').length,
    drops: Object.fromEntries(
      ['stale', 'busy', 'evicted', 'queue', 'backpressure'].map((key) => [
        key,
        peers.reduce((a, p) => a + (p.drops[key] || 0), 0),
      ]),
    ),
    accounts: new Set(members.filter((c) => c.name).map((c) => c.name)).size,
    connected: peers.filter((p) => p.links.length > 0).length,
    component: seen.size,
    edges,
    cross,
    missing,
    degree: stats(peers.map((p) => p.links.length)),
    minDegree: Math.min(...peers.map((p) => p.links.length)),
    maxAssigned: Math.max(...peers.map((p) => p.max)),
    pending: peers.reduce(
      (a, p) => a + Math.max(0, p.assigned - p.links.length),
      0,
    ),
    frames,
    issues: [...failed, ...peers.flatMap((p) => p.errors)].slice(0, 4),
  }
}
async function phase(name, span, work = async () => {}) {
  const before = counters()
  const old = members.length ? await graph() : undefined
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
      if (
        !Number.isInteger(h) ||
        !/^[0-9a-f]{64}$/i.test(head['psibase-block-id'])
      )
        throw Error('missing chain headers')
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
  const current = members.length ? await graph() : undefined
  report(name, {
    seconds: span / 1000,
    first: common[0],
    last,
    gaps: last - common[0] + 1 - common.length,
    bad,
    lag,
    links: links.map((n) => Object.values(n).map((x) => x.delta)),
    frames: subtract(counters(), before),
    graph: current,
    rtc: current
      ? subtract(
          current.frames,
          old?.frames || { sent: 0, live: 0, bytes: 0, repaired: 0 },
        )
      : undefined,
  })
  if (common.length < 2 || bad.length || last - common[0] + 1 !== common.length)
    throw Error('block divergence or missing heads')
}
async function collect() {
  return (
    await Promise.all(pages.map((p) => p.evaluate(() => window.qa.collect())))
  ).flat()
}
const probes = []
async function emit(i) {
  const body = randomBytes(210).toString('hex')
  const source = members[i]
  const r = await source.page.evaluate((v) => window.qa.emit(v), { i, body })
  if (!r.links) throw Error('publisher disconnected')
  probes.push({ i, body, at: r.at })
}
async function result() {
  const events = await collect()
  const all = [],
    remote = [],
    coverage = [],
    summaries = []
  let duplicates = 0
  for (const { i, body, at } of probes) {
    const lat = []
    for (const [n, log] of events) {
      if (n === i) continue
      const matches = log.filter((e) => e.body === body)
      if (!matches.length) continue
      duplicates += matches.length - 1
      const dt = matches[0].time - at
      lat.push(dt)
      all.push(dt)
      if (site(i) !== site(n)) remote.push(dt)
    }
    coverage.push(lat.length)
    summaries.push({ source: i, received: lat.length, latency: stats(lat) })
  }
  report('delivery', {
    probes: probes.length,
    expected: probes.length * (total - 1),
    received: all.length,
    duplicates,
    minimum: Math.min(...coverage),
    latency: stats(all),
    remote: stats(remote),
    summaries,
  })
  if (!probes.length || duplicates || Math.min(...coverage) !== total - 1)
    throw Error('delivery incomplete')
}
async function main() {
  chain = (await query(0, 'pit', '/common/chainid')).body.toLowerCase()
  await launch()
  report('launched', {
    groups: pages.length,
    chrome: browsers.length,
    total,
    room,
    sites: [0, 1, 2].map(
      (n) =>
        Array.from({ length: total }, (_, i) => i).filter((i) => site(i) === n)
          .length,
    ),
  })
  if (seconds) await phase('quiet', seconds * 1000)
  if (process.env.CONTROL_ONLY === '1') return
  async function establish() {
    const begin = now()
    for (let i = 0; i < total; i += 5) {
      await Promise.all(
        Array.from({ length: Math.min(5, total - i) }, (_, j) =>
          client(i + j, site(i + j)),
        ),
      )
      await sleep(Number(process.env.JOIN_MS || 145))
    }
    let last
    for (let i = 0; i < 140; i++) {
      last = await graph()
      if (i % 8 === 0) report('connecting', last)
      if (last.component === total && !last.pending && !last.missing) break
      if (failed.length > 15) break
      await sleep(500)
    }
    report('connected', {
      ...last,
      joinMs: Math.round(now() - begin),
      ...counters(),
    })
    if (
      last.pending ||
      last.missing ||
      last.component !== total ||
      last.maxAssigned > 8 ||
      last.accounts !== total ||
      last.identities !== total ||
      failed.length
    )
      throw Error('incomplete graph')
  }
  if (seconds) await phase('joining', seconds * 1000, establish)
  else await establish()
  if (seconds) await phase('idle', seconds * 1000)
  const run = async (go) => {
    const n = seconds ? (seconds - 8) * 2 : 3
    for (let j = 0; j < n; j++) {
      await sleep(Math.max(0, go + (seconds ? 4000 : 0) + j * 500 - now()))
      await emit((j * 37 + 9) % total)
    }
  }
  if (!external) {
    if (seconds) await phase('active', seconds * 1000, run)
    else {
      await run(now())
      await sleep(4200)
    }
    await result()
  }
  if (external) {
    report('observing', { seconds: external })
    await phase('browser', external * 1000)
    const events = await collect()
    const messages = new Map()
    for (const [i, log] of events)
      for (const item of log) {
        if (!messages.has(item.body)) messages.set(item.body, new Map())
        messages.get(item.body).set(i, item.time)
      }
    report('application', {
      quotes: [...messages.values()].map((m) => ({
        peers: m.size,
        observed: stats([...m.values()]),
        first: Math.min(...m.values()),
        last: Math.max(...m.values()),
      })),
    })
  }
  if (failed.length) throw Error('transport failures')
}
try {
  await main()
} catch (e) {
  console.error(e.message.slice(0, 140))
  process.exitCode = 1
} finally {
  stopping = true
  for (const c of members) if (c) c.sock.close()
  const finish = setTimeout(() => {
    for (const c of members)
      if (c && c.sock.readyState !== WebSocket.CLOSED) c.sock.terminate()
  }, 3000)
  finish.unref()
  await Promise.all(browsers.map((b) => b.close()))
  http.globalAgent.destroy()
  // Chrome's Playwright pipes can outlive a closed browser when many
  // renderers shut down together. This driver runs as a standalone CLI.
  setTimeout(() => process.exit(process.exitCode || 0), 5000).unref()
}
