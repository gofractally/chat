// Run one per participating psinode. The operator configures the graph.
// Only opaque RoomLink PSSZ frames cross this interface. A remote operator
// cannot supply a local URL, Host, authorization header or route identifier.
import http from 'node:http'
import https from 'node:https'
import { createHash } from 'node:crypto'
import { readFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'
import { setTimeout as sleep } from 'node:timers/promises'

const type = 'application/x-chat-link-v1'
const max = 512 * 1024
const path = '/chat/link/v1'
const digest = (value) => createHash('sha256').update(value).digest()
const headers = (body) => ({
  'Content-Type': type,
  'Content-Length': body.length,
})

async function collect(stream) {
  const length = Number(stream.headers['content-length'])
  if (stream.headers['content-type'] !== type || !(length > 0 && length <= max))
    throw Error('invalid frame header')
  const data = []
  let size = 0
  for await (const part of stream) {
    size += part.length
    if (size > length) throw Error('frame too large')
    data.push(part)
  }
  if (size !== length) throw Error('short frame')
  return Buffer.concat(data)
}
function post(transport, options, body, stop) {
  return new Promise((resolve, reject) => {
    const req = transport.request(
      {
        ...options,
        method: 'POST',
        headers: { ...headers(body), ...options.headers },
        signal: AbortSignal.any([stop, AbortSignal.timeout(4500)]),
      },
      (res) => {
        if (res.statusCode !== 200) {
          res.destroy()
          reject(Error('link HTTP ' + res.statusCode))
        } else {
          collect(res).then(resolve, reject)
        }
      },
    )
    req.on('error', reject)
    req.end(body)
  })
}
export function peerOrigin(value) {
  const url = new URL(value)
  if (
    url.protocol !== 'https:' ||
    url.username ||
    url.password ||
    url.pathname !== '/' ||
    url.search ||
    url.hash
  )
    throw Error('peer must be an HTTPS origin')
  return url.origin
}
export function federate(config, log = console.log) {
  const { socket, host, listen } = config
  const peers = [...new Set((config.peers || []).map(peerOrigin))]
  if (
    !socket ||
    !host ||
    !/^[a-zA-Z0-9.-]+$/.test(host) ||
    (!peers.length && !listen) ||
    peers.length > 16
  )
    throw Error(
      'expected local socket, base host and listener or up to 16 seeds',
    )
  const tls = {
    ca: readFileSync(config.ca),
    cert: readFileSync(config.cert),
    key: readFileSync(config.key),
    minVersion: 'TLSv1.3',
    rejectUnauthorized: true,
  }
  const localHeaders = { host: 'roomlink.' + host }
  if (config.authorizationFile)
    localHeaders.authorization = readFileSync(
      config.authorizationFile,
      'utf8',
    ).trim()
  const halt = new AbortController()
  const stop = halt.signal
  const local = (link, body) =>
    post(
      http,
      {
        socketPath: socket,
        path: '/link',
        headers: localHeaders,
      },
      Buffer.concat([link, body]),
      stop,
    )
  const outbound = async (origin) => {
    const url = new URL(path, origin)
    const link = digest(origin)
    const options = {
      ...tls,
      hostname: url.hostname,
      port: url.port || 443,
      path,
    }
    let delay = 0
    let connected = false
    let incoming = Buffer.alloc(0)
    while (!stop.aborted) {
      try {
        // A single outbound connection serves both directions, even behind NAT.
        const frame = await local(link, incoming)
        incoming = await post(https, options, frame, stop)
        if (!connected) log('Chat peer connected', origin)
        delay = 750
        connected = true
      } catch (err) {
        if (stop.aborted) break
        if (!delay || connected)
          log('Chat peer unavailable', origin, err.message)
        connected = false
        incoming = Buffer.alloc(0)
        delay = Math.min(15000, Math.max(1000, delay * 2))
      }
      await sleep(delay, undefined, { signal: stop }).catch(() => {})
    }
  }
  let server
  if (listen) {
    const last = new Map()
    server = https.createServer(
      {
        ...tls,
        requestCert: true,
        requestTimeout: 5000,
        headersTimeout: 5000,
        maxHeaderSize: 4096,
        keepAliveTimeout: 5000,
      },
      async (req, res) => {
        const refuse = (status) =>
          res.writeHead(status, { connection: 'close' }).end()
        if (!req.socket.authorized) return refuse(403)
        if (
          req.method !== 'POST' ||
          req.url !== path ||
          req.headers.origin ||
          req.headers['transfer-encoding']
        )
          return refuse(400)
        const cert = req.socket.getPeerCertificate()
        if (!cert.raw) return refuse(403)
        const link = digest(cert.raw)
        const key = link.toString('hex')
        const now = Date.now()
        for (const [id, t] of last) if (t < now - 60000) last.delete(id)
        if ((!last.has(key) && last.size >= 128) || now - last.get(key) < 300)
          return refuse(429)
        last.set(key, now)
        let frame
        try {
          frame = await collect(req)
        } catch {
          return refuse(400)
        }
        try {
          const body = await local(link, frame)
          res
            .writeHead(200, { ...headers(body), 'Cache-Control': 'no-store' })
            .end(body)
        } catch (err) {
          log('Local Chat link declined', err.message)
          refuse(502)
        }
      },
    )
    server.maxConnections = 128
    server.listen(listen.port, listen.address || '127.0.0.1', () =>
      log('Chat link listening', server.address().port),
    )
  }
  for (const origin of peers) void outbound(origin)
  return {
    server,
    close() {
      halt.abort()
      server?.close()
      server?.closeAllConnections()
    },
  }
}
if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(process.argv[1]).href
) {
  const relay = federate(JSON.parse(readFileSync(process.argv[2], 'utf8')))
  process.once('SIGINT', relay.close)
  process.once('SIGTERM', relay.close)
}
