// Run from a directory with Playwright. Pass two staged side-channels directories.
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
    const m = new URL(url).pathname.match(
      /^\/(0|1)\/(codec|pull|inventory)\.mjs$/,
    )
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
    // Give both implementations the same logical inputs. Each uses its
    // own codec for packing and reading the resulting datagram.
    const scope = crypto.getRandomValues(new Uint8Array(32))
    const ids = Array.from({ length: 64 }, (_, i) => BigInt(i))
    const replies = Array.from({ length: 16 }, (_, i) => ({
      id: i.toString(16).padStart(32, '0'),
      key: '02' + 'aa'.repeat(32),
      line: crypto.getRandomValues(new Uint8Array(560)),
    }))
    const scenarios = codecs.map(({ pack, unpack }) => {
      const encode = () => pack(scope, ids.slice(0, 32), ids.slice(32), replies)
      const frame = encode()
      const data = unpack(frame)
      if (
        data.offers.length !== 32 ||
        data.wants.length !== 32 ||
        data.replies.length !== 16
      )
        throw Error('round trip')
      return {
        bytes: frame.length,
        parse: () => unpack(frame).replies.length,
        pack: () => encode().length,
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
          if (sum !== (op === 'parse' ? 16 : scenarios[version].bytes) * count)
            throw Error('lost records')
          if (i) rounds[version].push((elapsed * 1000) / count)
        }
      rows[op] = rounds.map((raw) => ({
        medianUs: [...raw].sort((a, b) => a - b)[4],
        rawUs: raw,
      }))
    }
    return {
      bytes: scenarios.map((s) => s.bytes),
      iterationsPerRound: 2000,
      rounds: 9,
      rows,
    }
  })
  console.log(JSON.stringify({ chrome: browser.version(), ...result }, null, 2))
} finally {
  await browser.close()
}
