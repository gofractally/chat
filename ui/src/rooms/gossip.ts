// One transport per room. The host supplies authorized peers, a monotonic
// clock and verified storage. The mesh never handles attachments or bodies.
export const GOSSIP_PEERS = 8;
export const GOSSIP_RETRY_MS = 1500;
const RECENT = 512;
const PENDING_PER_PEER = 16;
const ATTEMPTS = 2;

/**
 * Index a consistent online roster. Doubling and appending either bit reaches
 * every slot in at most ceil(log2(count)) steps. Add the reverse edges and a
 * ring for alternative paths. No client needs to materialize the entire graph.
 */
export function neighbors(slot: number, count: number): number[] {
    if (!Number.isSafeInteger(count) || count < 2 || count > 0xffffffff || !Number.isInteger(slot) || slot < 0 || slot >= count) return [];
    const links = new Set([
        (slot * 2) % count,
        (slot * 2 + 1) % count,
        Math.floor(slot / 2),
        Math.floor((slot + count) / 2),
        (slot + count - 1) % count,
        (slot + 1) % count,
    ]);
    links.delete(slot);
    return [...links];
}

type Transport = {
    send(peer: string, kind: "have" | "want", id: Uint8Array): void;
    serve(peer: string, id: Uint8Array): void;
};
type Peer = {
    rejected: Map<string, number>;
    served: Map<string, { last: number; sends: number }>;
};
type Request = {
    id: Uint8Array;
    offers: Map<string, number>;
    source: string;
    deadline: number;
};

// Map keys compare all 128 bits. Only the original bytes cross the wire.
const keyOf = (id: Uint8Array) => (id instanceof Uint8Array && id.length === 16 ? String.fromCharCode(...id) : "");
function remember<T>(map: Map<string, T>, key: string, value: T, limit: number) {
    map.set(key, value);
    if (map.size > limit) map.delete(map.keys().next().value!);
}

export function createGossip(transport: Transport) {
    const peers = new Map<string, Peer>();
    // A muted ID is known but neither requested nor available for relay.
    const recent = new Map<string, Uint8Array | null>();
    const pending = new Map<string, Request>();

    function request(key: string, item: Request, now: number) {
        // Try every independent source before retrying a lost packet.
        let next = "",
            attempts = ATTEMPTS;
        for (const [peer, count] of item.offers) {
            if (count < attempts) {
                next = peer;
                attempts = count;
            }
        }
        if (!next) {
            pending.delete(key);
            return;
        }
        item.source = next;
        item.deadline = now + GOSSIP_RETRY_MS;
        item.offers.set(next, attempts + 1);
        transport.send(next, "want", item.id);
    }

    function setPeers(names: readonly string[], now: number) {
        const active = new Set<string>();
        for (const name of names) {
            if (name) active.add(name);
            if (active.size === GOSSIP_PEERS) break;
        }
        for (const peer of peers.keys()) if (!active.has(peer)) peers.delete(peer);
        for (const peer of active) {
            if (!peers.has(peer)) {
                peers.set(peer, { rejected: new Map(), served: new Map() });
            }
        }
        for (const [key, item] of pending) {
            for (const peer of item.offers.keys()) if (!peers.has(peer)) item.offers.delete(peer);
            if (!peers.has(item.source)) request(key, item, now);
        }
    }

    function have(peer: string, id: Uint8Array, now: number) {
        const remote = peers.get(peer),
            key = keyOf(id);
        if (!remote || !key || recent.has(key) || (remote.rejected.get(key) ?? -Infinity) > now) return;
        const item = pending.get(key);
        if (item?.offers.has(peer)) return;
        // One peer cannot consume another's entire pull budget. There are
        // at most GOSSIP_PEERS * PENDING_PER_PEER outstanding advertisements.
        let count = 0;
        for (const other of pending.values()) if (other.offers.has(peer) && ++count >= PENDING_PER_PEER) return;
        if (item) {
            item.offers.set(peer, 0);
            return;
        }
        const pull = { id: id.slice(), offers: new Map([[peer, 0]]), source: "", deadline: 0 };
        pending.set(key, pull);
        request(key, pull, now);
    }

    function want(peer: string, id: Uint8Array, now = 0) {
        const remote = peers.get(peer),
            key = keyOf(id);
        const known = recent.get(key);
        if (!remote || !known) return;
        const last = remote.served.get(key);
        if (last && (last.sends >= ATTEMPTS || now - last.last < GOSSIP_RETRY_MS / 2)) return;
        remember(remote.served, key, { last: now, sends: (last?.sends ?? 0) + 1 }, RECENT);
        transport.serve(peer, known);
    }

    function suppress(id: Uint8Array) {
        const key = keyOf(id);
        if (!key) return;
        pending.delete(key);
        if (!recent.has(key) && recent.size === RECENT) drop(recent.keys().next().value!);
        recent.set(key, null);
    }
    function seed(id: Uint8Array) {
        const key = keyOf(id);
        if (!key || recent.has(key)) return false;
        pending.delete(key);
        if (recent.size === RECENT) drop(recent.keys().next().value!);
        recent.set(key, id.slice());
        return true;
    }

    function publish(id: Uint8Array, _now: number, from?: string) {
        const key = keyOf(id);
        const pull = pending.get(key);
        if (from !== undefined && pull?.source !== from) return false;
        if (!seed(id)) return false;
        const stored = recent.get(key)!;
        for (const peer of peers.keys()) if (!pull?.offers.has(peer)) transport.send(peer, "have", stored);
        return true;
    }

    function reject(peer: string, id: Uint8Array, now: number) {
        const key = keyOf(id),
            pull = pending.get(key);
        if (pull?.source !== peer) return;
        pull.offers.delete(peer);
        remember(peers.get(peer)!.rejected, key, now + 4 * GOSSIP_RETRY_MS, RECENT);
        request(key, pull, now);
    }

    function tick(now: number) {
        for (const [key, item] of pending) {
            if (now < item.deadline) continue;
            if (item.offers.get(item.source) === ATTEMPTS) reject(item.source, item.id, now);
            else request(key, item, now);
        }
    }

    function next() {
        let deadline = Infinity;
        for (const pull of pending.values()) deadline = Math.min(deadline, pull.deadline);
        return deadline === Infinity ? undefined : deadline;
    }

    function drop(key: string) {
        recent.delete(key);
        pending.delete(key);
        for (const peer of peers.values()) {
            peer.served.delete(key);
            peer.rejected.delete(key);
        }
    }

    return {
        setPeers,
        seed,
        suppress,
        publish,
        have,
        want,
        reject,
        tick,
        next,
        forget: (id: Uint8Array) => drop(keyOf(id)),
        // A relaxed policy can make a hidden post eligible again. Clear
        // negative entries only. The next verified body still needs a policy check.
        restore() {
            for (const [key, id] of recent) if (id === null) drop(key);
        },
        knows: (id: Uint8Array) => recent.has(keyOf(id)),
        requested: (peer: string, id: Uint8Array) => pending.get(keyOf(id))?.source === peer,
    };
}
