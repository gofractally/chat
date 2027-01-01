// Run from the QA directory containing Playwright. Pass the Chat side-channels directory.
import { chromium } from 'playwright'
import { resolve } from 'node:path'
const root = resolve(process.argv[2] || '.')
const browser = await chromium.launch({ channel: 'chrome', headless: true })
try {
  const page = await browser.newPage()
  const origin = 'http://127.0.0.1:4791/'
  await page.route('**/*', (r) => {
    const url = r.request().url()
    if (url === origin)
      return r.fulfill({ contentType: 'text/html', body: '<body></body>' })
    for (const file of ['codec.mjs', 'judge.wasm'])
      if (url === origin + file)
        return r.fulfill({
          path: resolve(root, file),
          contentType: file.endsWith('wasm')
            ? 'application/wasm'
            : 'text/javascript',
        })
    return r.abort()
  })
  await page.goto(origin)
  const result = await page.evaluate(async () => {
    const { judge, hash } = await import('/codec.mjs')
    const wasm = await WebAssembly.compileStreaming(fetch('/judge.wasm'))
    const checkers = {
      wasm: await judge(wasm, 'wasm'),
      webcrypto: await judge(wasm, 'webcrypto'),
    }
    const policy = { ttl: 15, every: 1000 },
      scope = await hash('channel/qa')
    const count = 1000
    const signers = await Promise.all(
      Array.from({ length: 32 }, () => judge(wasm, 'wasm')),
    )
    const cases = Array.from({ length: count }, (_, i) => {
      const actor = (i % signers.length) + 1,
        author = signers[actor - 1]
      const line = author.sign(
        scope,
        actor,
        1,
        10000,
        i,
        15,
        [],
        crypto.getRandomValues(new Uint8Array(206)),
      )
      return [
        scope,
        actor,
        { key: author.key, version: 1 },
        10000,
        policy,
        0,
        false,
        line,
      ]
    })
    async function run(key, n) {
      const checker = checkers[key]
      const start = performance.now()
      for (let j = 0; j < n; j++) {
        if (!(await checker.verify(...cases[j])))
          throw Error('valid line refused')
      }
      return performance.now() - start
    }
    for (const k of Object.keys(checkers)) await run(k, 120)
    const times = { webcrypto: [], wasm: [] }
    for (let i = 0; i < 5; i++) {
      const sequence = Object.keys(checkers)
      if (i % 2) sequence.reverse()
      for (const key of sequence) times[key].push(await run(key, count))
    }
    for (const args of cases) {
      const a = await checkers.webcrypto.verify(...args)
      const b = await checkers.wasm.verify(...args)
      if (!a || !b || JSON.stringify(a) !== JSON.stringify(b))
        throw Error('different result')
      const bad = args.at(-1).slice()
      // Flip a bit in the signed record, keeping its attached body intact.
      bad[6 + 16] ^= 1
      for (const j of Object.values(checkers))
        if (await j.verify(...args.slice(0, -1), bad))
          throw Error('mutation accepted')
    }
    const median = (v) => [...v].sort((a, b) => a - b)[Math.floor(v.length / 2)]
    // Equal total concurrency. Workers receive only public keys and signed
    // lines. Include the structured clone of both request and decoded result.
    const script = new Blob(
      [
        `
      import { judge } from '${location.origin}/codec.mjs'
      let checker
      onmessage = async ({data}) => {
        if (data.module) {
          checker = await judge(data.module, 'webcrypto')
          postMessage('ready')
        } else postMessage([data.id, await checker.verify(...data.args)])
      }
    `,
      ],
      { type: 'text/javascript' },
    )
    const url = URL.createObjectURL(script)
    async function spawn() {
      const worker = new Worker(url, { type: 'module' })
      const waiting = new Map()
      await new Promise((resolve, reject) => {
        worker.onmessage = resolve
        worker.onerror = reject
        worker.postMessage({ module: wasm })
      })
      worker.onmessage = ({ data: [id, line] }) => {
        waiting.get(id)(line)
        waiting.delete(id)
      }
      return {
        check(id, args) {
          return new Promise((resolve) => {
            waiting.set(id, resolve)
            worker.postMessage({ id, args })
          })
        },
        stop() {
          worker.terminate()
        },
      }
    }
    const pool = await Promise.all(Array.from({ length: 4 }, spawn))
    const concurrency = 16
    async function timed(n, size) {
      const start = performance.now()
      await Promise.all(
        Array.from({ length: concurrency }, async (_, slot) => {
          for (let i = slot; i < size; i += concurrency) {
            const args = cases[i % count]
            const result = await (n
              ? pool[slot % n].check(i, args)
              : checkers.webcrypto.verify(...args))
            if (result?.bytes?.length !== 206)
              throw Error('worker verification failed')
          }
        }),
      )
      return performance.now() - start
    }
    const workerRounds = { 0: [], 1: [], 4: [] }
    const modes = [0, 1, 4]
    for (const n of modes) await timed(n, 320)
    for (let i = 0; i < 6; ++i) {
      for (const n of modes) workerRounds[n].push(await timed(n, 3000))
      modes.push(modes.shift())
    }
    pool.forEach((w) => w.stop())
    URL.revokeObjectURL(url)
    return {
      concurrency,
      workerCountPerRound: 3000,
      workerRounds,
      count,
      keys: signers.length,
      body: 206,
      roundMs: times,
      wasmMs: median(times.wasm) / count,
      webcryptoMs: median(times.webcrypto) / count,
      speedup: median(times.wasm) / median(times.webcrypto),
    }
  })
  console.log(JSON.stringify({ chrome: browser.version(), ...result }))
} finally {
  await browser.close()
}
