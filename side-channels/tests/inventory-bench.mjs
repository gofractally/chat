// Run from a directory with Playwright. Pass two v4 side-channels directories.
import { chromium } from 'playwright'
import { resolve } from 'node:path'
const roots = process.argv.slice(2)
if (roots.length !== 2)
  throw Error('Expected baseline and candidate side-channels directories')
const browser = await chromium.launch({ channel: 'chrome', headless: true })
try {
  const page = await browser.newPage()
  const origin = 'http://127.0.0.1:4791/'
  await page.route('**/*', (r) => {
    const url = r.request().url()
    if (url === origin)
      return r.fulfill({ contentType: 'text/html', body: '<body></body>' })
    const m = new URL(url).pathname.match(/^\/(0|1)\/(codec|pull)\.mjs$/)
    if (!m) return r.abort()
    return r.fulfill({
      path: resolve(roots[Number(m[1])], m[2] + '.mjs'),
      contentType: 'text/javascript',
    })
  })
  await page.goto(origin)
  const result = await page.evaluate(async () => {
    const codecs = await Promise.all([
      import('/0/pull.mjs'),
      import('/1/pull.mjs'),
    ])
    // One binary v4 fixture, 32 ads, 32 requests and 16 signed-line-sized
    // records. No signing, routing or verification in this codec measurement.
    const frame = new Uint8Array(38 + 64 * 8 + 16 * (51 + 560))
    crypto.getRandomValues(frame)
    frame[0] = 5
    frame.set([32, 0, 32, 0, 16], 33)
    for (let at = 38 + 64 * 8; at < frame.length; at += 611) {
      frame[at] = 560 & 255
      frame[at + 1] = 560 >> 8
      frame[at + 18] = 2
    }
    const scope = frame.subarray(1, 33)
    const scenarios = codecs.map(({ pack, unpack }) => {
      const { offers, wants, replies } = unpack(frame)
      for (const r of replies) {
        if (r.record) {
          r.record = new Uint8Array(r.record)
          r.line = r.record.subarray(49)
        } else r.key = r.key.toHex()
      }
      const encode = () => pack(scope, offers, wants, replies)
      const check = encode()
      if (
        check.length !== frame.length ||
        !frame.every((v, i) => check[i] === v)
      )
        throw Error('round trip')
      return {
        parse: () => unpack(frame).replies.length,
        pack: () => encode()[37],
      }
    })
    const rows = {}
    for (const op of ['parse', 'pack']) {
      const rounds = [[], []],
        count = 2000
      for (let i = 0; i < 10; i++)
        for (const version of i % 2 ? [0, 1] : [1, 0]) {
          const work = scenarios[version][op]
          let sum = 0
          const t = performance.now()
          for (let n = 0; n < count; ++n) sum += work()
          const elapsed = performance.now() - t
          if (sum !== 16 * count) throw Error('lost records')
          if (i) rounds[version].push((elapsed * 1000) / count)
        }
      rows[op] = rounds.map((raw) => ({
        medianUs: [...raw].sort((a, b) => a - b)[4],
        rawUs: raw,
      }))
    }
    return { bytes: frame.length, iterationsPerRound: 2000, rounds: 9, rows }
  })
  console.log(JSON.stringify({ chrome: browser.version(), ...result }, null, 2))
} finally {
  await browser.close()
}
