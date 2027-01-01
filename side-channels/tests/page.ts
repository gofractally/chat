// Shared Chrome renderer, independent Chat actors, signing keys and data channels.
// The driver bridges only XIntro to the disposable nodes' Unix sockets.
import { inventory } from '../inventory.mjs'
import { publicRoom } from '../public.mjs'
import { bytes, hex } from '../codec.mjs'
import { codecs } from './codec'
const modulePromise = WebAssembly.compileStreaming(fetch('/judge.wasm'))
const sessions = new Map()
const time = () => performance.timeOrigin + performance.now()
const frames = {
  sent: 0,
  bytes: 0,
  short: 0,
  full: 0,
  wants: 0,
  bodies: 0,
}
const original = RTCDataChannel.prototype.send
RTCDataChannel.prototype.send = function (data) {
  if (data instanceof Uint8Array) {
    frames.sent++
    frames.bytes += data.length
    const packet = inventory.view(data)
    frames.short += packet.get('offers').length
    frames.full += packet.get('exact_offers').length
    frames.wants +=
      packet.get('wants').length + packet.get('exact_wants').length
    frames.bodies += packet.get('replies').length
  }
  return original.call(this, data)
}
window.qa = {
  start({ i, chain, room }) {
    const s = { events: [], errors: [], assigned: 0, max: 0 }
    sessions.set(i, s)
    s.channel = publicRoom({
      module: modulePromise,
      chain,
      ref: { room, protocolOwner: 'pit', protocolName: 'orders', major: 1 },
      policy: {
        revision: 1,
        ttl: 60,
        minRemainingMs: 3000,
        keep: 512,
        maxBytes: 320,
        every: 1000,
        perSecond: 100,
      },
      ice: async () => [],
      codec: {
        open: async (j) => codecs.join.encodeChecked(j),
        signal: async (p) =>
          codecs.signal.encodeChecked({
            ...p,
            peer: BigInt(p.peer),
            attempt: BigInt(p.attempt),
          }),
        read: async (data) => {
          const v = codecs.update.decode(data)
          if (v.id) s.id = String(v.id)
          return v
        },
      },
      subscribe(service, receive, lost) {
        if (service !== 'x-rooms') throw Error('wrong service')
        s.accept = receive
        return {
          open: (d) => window.toIntro(i, 240, hex(d)).catch(lost),
          write: (d) => window.toIntro(i, 241, hex(d)).catch(lost),
          close: () => window.toIntro(i, 242, '').catch(() => {}),
        }
      },
      receive: async (data, author) => {
        s.events.push({ time: time(), author, body: hex(data) })
      },
      update: ({ assigned }) => {
        s.assigned = assigned
        s.max = Math.max(s.max, assigned)
      },
      report: (e) => s.errors.push(e.message),
    })
  },
  deliver(i, data) {
    sessions.get(i)?.accept(bytes(data))
  },
  stats() {
    return {
      frames,
      peers: [...sessions].map(([i, s]) => ({
        i,
        id: s.id,
        verifier: s.channel.verifier(),
        drops: s.channel.drops(),
        assigned: s.assigned,
        max: s.max,
        links: s.channel.connections(),
        errors: s.errors.slice(-2),
      })),
    }
  },
  collect() {
    return [...sessions].map(([i, s]) => [i, s.events.splice(0)])
  },
  async emit({ i, body }) {
    const data = bytes(body)
    const at = time()
    const links = await sessions.get(i).channel.publish(data, 15000)
    return { at, links }
  },
  stop(i) {
    sessions.get(i)?.channel.close()
    sessions.delete(i)
  },
}
