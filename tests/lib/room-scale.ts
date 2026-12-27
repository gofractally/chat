// The simulation replaces sockets and clocks with deterministic delivery waves.
// It uses the production pull protocol and PSSZ envelope codec. Service-side
// signing, disk I/O, ICE negotiation and network framing are outside this test.
import { createGossip, GOSSIP_PEERS, neighbors } from "../../ui/src/rooms/gossip";
import { decodeFrame, encodeFrame, decodeHint, encodeHint, Kind } from "../../ui/src/rooms/wire";

const { have: HAVE, want: WANT, data: DATA } = Kind;
const room = "townhall";
const tag = Uint8Array.of(0x9f, 0x96, 0x2d, 0xc9, 0xad, 0xfa, 0x0c, 0x70); // SHA-256(room), first 8 bytes
const id = Uint8Array.from({ length: 16 }, (_, i) => i + 1);
// The 256 bytes stand in for a verified signed line with a 36-byte Files
// reference. The corresponding 256 KiB image is never given to this transport.
const line = new Uint8Array(256);
line.set([1, 0x55, 0x12, 0x20, ...id, ...id], line.length - 36);
const payload = new Uint8Array(id.length + line.length);
payload.set(id);
payload.set(line, id.length);

type Packet = { from: number; to: number; wire: Uint8Array };

export function broadcast(registered: number, online: number, faults = false) {
    // The discovery fixture owns one directory. Individual nodes receive only
    // their few live neighbors, never a copy of the registration list.
    const members = Array.from({ length: registered }, (_, i) => ({ account: "p" + i, online: (i * 7919) % registered < online }));
    const active = members.filter((m) => m.online).map((m) => m.account);
    if (active.length !== online) throw Error("Expected a permutation of the roster");
    return deliver(
        members.length,
        active,
        active.map((_, i) => neighbors(i, active.length)),
        faults,
    );
}

function deliver(registered: number, active: string[], links: number[][], faults: boolean) {
    const slots = new Map(active.map((name, i) => [name, i]));
    const online = active.length;
    const uploaded = new Uint32Array(online),
        downloads = new Uint8Array(online);
    let round: Packet[] = [];
    let now = 0,
        arrived = 1,
        hops = 0,
        inventory = 0,
        requests = 0,
        bodies = 0,
        lost = 0,
        dataBytes = 0,
        controlBytes = 0;
    function send(from: number, peer: string, kind: typeof HAVE | typeof WANT | typeof DATA, bytes: Uint8Array) {
        const to = slots.get(peer);
        if (to === undefined || !links[from]!.includes(to)) throw Error("Transmission outside the live neighborhood");
        const wire = kind === DATA ? encodeFrame(kind, room, bytes) : encodeHint(kind, tag, bytes);
        if (kind === DATA) {
            bodies++;
            dataBytes += wire.length;
        } else {
            kind === HAVE ? inventory++ : requests++;
            controlBytes += wire.length;
        }
        uploaded[from] = uploaded[from]! + wire.length;
        // One neighbor withholds all data on a link. A different link drops
        // one request. Both recipients must eventually select another path.
        if (faults && ((kind === DATA && from === 0 && to === 1) || (kind === WANT && to === 0 && from === online - 1 && !lost))) {
            lost++;
            return;
        }
        round.push({ from, to, wire });
    }
    const nodes = active.map((_, i) =>
        createGossip({
            send(peer, kind, key) {
                send(i, peer, kind === "have" ? HAVE : WANT, key);
            },
            serve(peer, key) {
                if (!key.every((v, j) => v === id[j])) throw Error("Wrong body requested");
                send(i, peer, DATA, payload);
            },
        }),
    );
    for (let i = 0; i < nodes.length; i++)
        nodes[i]!.setPeers(
            links[i]!.map((peer) => active[peer]!),
            now,
        );
    nodes[0]!.publish(id, now);
    for (let wave = 1; wave <= 100; wave++) {
        if (!round.length) {
            let at = Infinity;
            for (const node of nodes) at = Math.min(at, node.next() ?? Infinity);
            if (at === Infinity) break;
            now = at;
            for (const node of nodes) node.tick(now);
        }
        const packets = round;
        round = [];
        now += 20;
        for (const { from, to, wire } of packets) {
            const frame = decodeHint(wire, tag) ?? decodeFrame(wire);
            if (!frame || ("room" in frame && frame.room !== room)) throw Error("Invalid room envelope");
            const sender = active[from]!,
                node = nodes[to]!,
                { kind, body } = frame;
            if (kind === HAVE) node.have(sender, body, now);
            else if (kind === WANT) node.want(sender, body, now);
            else if (kind === DATA) {
                const key = body.subarray(0, 16);
                if (!node.requested(sender, key) || body.length !== payload.length || !node.publish(key, now, sender))
                    throw Error("Unrequested, repeated or oversized record");
                downloads[to] = downloads[to]! + 1;
                arrived++;
                hops = wave / 3;
            } else throw Error("Unexpected frame type");
        }
    }
    if (round.length || nodes.some((n) => n.next() !== undefined)) throw Error("Mesh did not quiesce");
    return {
        registered,
        online: nodes.length,
        arrived,
        hops,
        lost,
        inventory,
        requests,
        bodies,
        controlBytes,
        dataBytes,
        maxDegree: Math.max(...links.map((l) => l.length)),
        maxUpload: Math.max(...uploaded),
        maxDownloads: Math.max(...downloads),
        reached: nodes.filter((n) => n.knows(id)).length,
    };
}

// A separate discovery model for rooms with *no* online directory. A client
// sees random registered accounts. Only the harness knows which answer.
// Peer selection assumes uniform samples, permission to connect and no NAT
// failures. This is a connectivity experiment, not a wall-clock prediction.
export function sampleRoom(budget: number, seed = 0x71931, runBroadcast = false) {
    const registered = 100000,
        online = 10000;
    const members = Array.from({ length: registered }, (_, i) => ({ account: "p" + i, slot: -1 }));
    const active = Array.from({ length: online }, (_, i) => i * 10);
    for (const [slot, id] of active.entries()) members[id]!.slot = slot;
    const links = active.map(() => new Set<number>());
    function draw(n: number) {
        seed ^= seed << 13;
        seed ^= seed >>> 17;
        seed ^= seed << 5;
        return Math.floor(((seed >>> 0) * n) / 4294967296);
    }
    function inspect() {
        const visited = new Uint8Array(online);
        let components = 0,
            reached = 0,
            isolated = 0,
            degree = 0,
            low = 0,
            max = 0;
        const frontier: number[] = [];
        for (let i = 0; i < online; i++) {
            const size = links[i]!.size;
            degree += size;
            if (!size) isolated++;
            if (size < 4) low++;
            max = Math.max(max, size);
            if (visited[i]) continue;
            components++;
            visited[i] = 1;
            frontier.push(i);
            while (frontier.length) {
                const slot = frontier.pop()!;
                if (components === 1) reached++;
                for (const other of links[slot]!)
                    if (!visited[other]) {
                        visited[other] = 1;
                        frontier.push(other);
                    }
            }
        }
        return { reached, unreachable: online - reached, components, isolated, low, mean: degree / online, max };
    }
    function fill() {
        const issued = new Uint16Array(online);
        const offers: number[] = [];
        let tried = 0,
            answered = 0,
            accepted = 0,
            waves = 0;
        for (let round = 0; round < budget; round++) {
            offers.length = 0;
            const before = tried;
            const start = draw(online);
            for (let n = 0; n < online; n++) {
                const i = (start + n) % online;
                const remaining = Math.min(2, 4 - links[i]!.size, budget - issued[i]!);
                for (let attempt = 0; attempt < remaining; attempt++) {
                    tried++;
                    issued[i] = issued[i]! + 1;
                    const peer = members[draw(registered)]!.slot;
                    if (peer !== -1 && peer !== i) {
                        offers.push(i, peer);
                    }
                }
            }
            if (before === tried) break;
            waves++;
            for (let j = 0; j < offers.length; j += 2) {
                answered++;
                const a = offers[j]!,
                    b = offers[j + 1]!;
                const left = links[a]!,
                    right = links[b]!;
                if (left.size >= GOSSIP_PEERS || right.size >= GOSSIP_PEERS || left.has(b)) continue;
                left.add(b);
                right.add(a);
                accepted++;
            }
        }
        issued.sort();
        return { ...inspect(), tried, answered, accepted, waves, p95: issued[9500]!, most: issued[online - 1]! };
    }
    const initial = fill();
    // Replace a fifth of the live members with previously offline accounts.
    // None of their old edges transfer to the replacement devices.
    for (let i = 4; i < online; i += 5) {
        for (const other of links[i]!) links[other]!.delete(i);
        links[i]!.clear();
        const old = active[i]!;
        members[old]!.slot = -1;
        active[i] = old + 1;
        members[old + 1]!.slot = i;
    }
    const churn = inspect();
    const repair = fill();
    const delivery = runBroadcast
        ? deliver(
              registered,
              active.map((i) => members[i]!.account),
              links.map((l) => [...l]),
              false,
          )
        : undefined;
    return { initial, churn, repair, delivery };
}
