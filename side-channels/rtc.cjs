// Smoke test with real Chrome WebRTC. The harness relays SDP, never room frames.
const assert = require('node:assert/strict')
const { chromium } = require('playwright')
const path = require('node:path')

async function main() {
  const browser = await chromium.launch({ channel: 'chrome', headless: true })
  const errors = []
  try {
    const pages = [],
      roster = {}
    for (const actor of ['1', '2', '3']) {
      const page = await browser.newPage()
      pages.push(page)
      page.on('pageerror', (e) => errors.push(e.message))
      page.setDefaultTimeout(10000)
      await page.route('http://127.0.0.1:4791/**', (r) => {
        const k = new URL(r.request().url()).pathname.slice(1)
        if (!k)
          return r.fulfill({ contentType: 'text/html', body: '<body></body>' })
        if (
          ![
            'codec.mjs',
            'work.mjs',
            'host.mjs',
            'pull.mjs',
            'webrtc.mjs',
            'judge.wasm',
          ].includes(k)
        )
          return r.abort()
        return r.fulfill({
          path: path.join(__dirname, k),
          contentType: k.endsWith('wasm')
            ? 'application/wasm'
            : 'text/javascript',
        })
      })
      await page.goto('http://127.0.0.1:4791/')
      const key = await page.evaluate(async (actor) => {
        const { createHost } = await import('/host.mjs')
        const { carrier } = await import('/webrtc.mjs')
        const routes = carrier()
        window.host = await createHost({
          module: await WebAssembly.compileStreaming(fetch('/judge.wasm')),
          actor,
          chain: 'rtc-test',
          member: (id) => window.members[id],
          send: routes.send,
          grant: (app, ref) => app === 'sketch' && ref.room === 'studio',
          policy: () => ({
            revision: 1,
            work: 2,
            start: () => ({
              block: 10,
              id: new Uint8Array(32).fill(42),
              madeMs: Date.now() - 1000,
            }),
            ttl: 60,
            keep: 40,
            every: 1000,
            perSecond: 30,
            maxBytes: 256,
          }),
        })
        window.negotiate = async (peer, remote) => {
          const pc = new RTCPeerConnection({ iceServers: [] })
          window.links ??= {}
          window.links[peer] = pc
          routes.attach(host, peer, pc, !remote)
          if (remote) await pc.setRemoteDescription(remote)
          await pc.setLocalDescription()
          if (pc.iceGatheringState !== 'complete')
            await new Promise((done) => {
              pc.onicegatheringstatechange = () => {
                if (pc.iceGatheringState === 'complete') done()
              }
            })
          return pc.localDescription.toJSON()
        }
        window.read = async (k) =>
          (await streams[k].snapshot()).events.map((e) => [
            e.author,
            ...e.bytes,
          ])
        return host.key
      }, actor)
      roster[actor] = { key, version: 1 }
    }
    for (const p of pages)
      await p.evaluate(async (roster) => {
        window.members = roster
        window.streams = {}
        for (const protocolName of ['ink', 'pointer']) {
          streams[protocolName] = await host.forApp('sketch').open(
            {
              room: 'studio',
              protocolOwner: 'sketch',
              protocolName,
              major: 1,
            },
            'publish',
          )
        }
      }, roster)
    const [a, b, c] = pages
    async function join(i, j) {
      const offer = await pages[i - 1].evaluate(
        (key) => negotiate(key),
        String(j),
      )
      const answer = await pages[j - 1].evaluate(
        ([key, o]) => negotiate(key, o),
        [String(i), offer],
      )
      await pages[i - 1].evaluate(
        ([key, s]) => links[key].setRemoteDescription(s),
        [String(j), answer],
      )
      await pages[i - 1].waitForFunction(
        (key) => links[key].connectionState === 'connected',
        String(j),
      )
    }
    async function until(p, length) {
      const end = Date.now() + 6500
      while (Date.now() < end) {
        const result = await p.evaluate(async () => [
          (await read('ink')).length,
          (await read('pointer')).length,
        ])
        if (result[0] === length && result[1] === 1) return
        await new Promise((resolve) => setTimeout(resolve, 25))
      }
      throw Error('Timed out waiting for stream updates')
    }
    await join(1, 2)
    await a.evaluate(async () => {
      await streams.ink.publish(Uint8Array.of(0, 255, 1))
      await streams.pointer.publish(Uint8Array.of(7))
    })
    await until(b, 1)
    await join(2, 3)
    await until(c, 1)
    assert.deepEqual(await c.evaluate(() => read('ink')), [['1', 0, 255, 1]])
    assert.deepEqual(await c.evaluate(() => read('pointer')), [['1', 7]])
    await c.evaluate(() => streams.ink.publish(Uint8Array.of(8, 9)))
    await until(a, 2)
    assert.deepEqual(
      await a.evaluate(() => read('ink')),
      await c.evaluate(() => read('ink')),
    )
    await b.evaluate(() => {
      members['1'].banned = true
      host.sweep()
    })
    assert.deepEqual(await b.evaluate(() => read('ink')), [['3', 8, 9]])
    assert.deepEqual(await b.evaluate(() => read('pointer')), [])
    assert.deepEqual(errors, [])
    console.log(
      'Three Chrome contexts passed live relay, protocol isolation, late repair and removal.',
    )
  } finally {
    await browser.close()
  }
}
main().catch((e) => {
  console.error(e)
  process.exitCode = 1
})
