import { createGossip, neighbors, GOSSIP_PEERS, GOSSIP_RETRY_MS } from "../../ui/src/rooms/gossip";
import { suite } from "../spec";
import { broadcast, sampleRoom } from "./room-scale";

const { describe, expect, it } = suite("lib/room-mesh");
function id(n: number) {
    const bytes = new Uint8Array(16);
    new DataView(bytes.buffer).setUint32(12, n);
    return bytes;
}
const one = id(1);
function fixture() {
    const events: string[] = [];
    const mesh = createGossip({
        send(peer, kind, key) {
            events.push(kind + " " + peer + " " + key.length);
        },
        serve(peer, key) {
            events.push("data " + peer + " " + key.length);
        },
    });
    mesh.setPeers(["alice", "bob", "carol"], 0);
    return { events, mesh };
}

describe("room inventory", () => {
    it("chooses symmetric links, including odd, small and non-power-of-two rosters", () => {
        expect(neighbors(0, 0)).toEqual([]);
        expect(neighbors(0, 1)).toEqual([]);
        expect(neighbors(3, 3)).toEqual([]);
        for (const n of [2, 3, 4, 5, 7, 16, 17, 100, 243]) {
            for (let i = 0; i < n; i++) {
                const peers = neighbors(i, n);
                expect(peers.length).toBeLessThanOrEqual(6);
                expect(peers.includes(i)).toBe(false);
                for (const p of peers) expect(neighbors(p, n)).toContain(i);
            }
        }
    });

    it("requests a record once, ignores duplicate offers and forwards only its ID to new recipients", () => {
        const { events, mesh } = fixture();
        mesh.have("alice", one, 0);
        mesh.have("alice", one.slice(), 10);
        mesh.have("bob", one, 20);
        expect(mesh.requested("alice", one)).toBe(true);
        expect(mesh.publish(one, 25, "bob")).toBe(false);
        expect(mesh.publish(one, 30, "alice")).toBe(true);
        expect(mesh.publish(one, 35, "alice")).toBe(false);
        mesh.have("bob", one, 40);
        mesh.tick(5000);
        expect(events).toEqual(["want alice 16", "have carol 16"]);
        expect(mesh.next()).toBeUndefined();
    });

    it("fails over on a deadline, rejects a bad body and drops a late reply", () => {
        const { events, mesh } = fixture();
        mesh.have("alice", one, 10);
        mesh.have("bob", one, 15);
        mesh.have("carol", one, 20);
        const due = 10 + GOSSIP_RETRY_MS;
        expect(mesh.next()).toBe(due);
        mesh.tick(due - 1);
        expect(events).toHaveLength(1);
        mesh.tick(due);
        expect(mesh.publish(one, due + 1, "alice")).toBe(false);
        mesh.reject("bob", one, due + 2);
        expect(events).toEqual(["want alice 16", "want bob 16", "want carol 16"]);
        expect(mesh.publish(one, due + 3, "carol")).toBe(true);
        expect(mesh.next()).toBeUndefined();
    });

    it("bounds retransmits even if a supplier withholds everything", () => {
        const { events, mesh } = fixture();
        mesh.have("alice", one, 0);
        mesh.tick(GOSSIP_RETRY_MS);
        mesh.tick(2 * GOSSIP_RETRY_MS);
        mesh.have("alice", one, 2 * GOSSIP_RETRY_MS + 1);
        expect(mesh.next()).toBeUndefined();
        expect(events).toEqual(["want alice 16", "want alice 16"]);
        mesh.have("bob", one, 2 * GOSSIP_RETRY_MS + 2);
        expect(mesh.requested("bob", one)).toBe(true);
    });

    it("does not push history on reconnect and cancels pending requests on history import or eviction", () => {
        const { events, mesh } = fixture();
        mesh.seed(id(0));
        mesh.have("alice", one, 0);
        mesh.have("bob", one, 0);
        mesh.setPeers(["bob", "dan"], 1);
        expect(mesh.requested("bob", one)).toBe(true);
        mesh.seed(one);
        expect(mesh.publish(one, 2, "bob")).toBe(false);
        mesh.have("dan", id(2), 3);
        mesh.forget(id(2));
        expect(mesh.publish(id(2), 4, "dan")).toBe(false);
        mesh.setPeers([], 5);
        mesh.setPeers(["alice"], 6);
        mesh.tick(5000);
        expect(events).toEqual(["want alice 16", "want bob 16", "want dan 16"]);
        expect(mesh.knows(one)).toBe(true);
        expect(mesh.knows(id(2))).toBe(false);
        expect(mesh.next()).toBeUndefined();
    });

    it("stops relaying a muted author even on a direct request or a late delivery", () => {
        const { mesh, events } = fixture();
        mesh.seed(id(2));
        mesh.have("alice", one, 0);
        mesh.suppress(one);
        mesh.suppress(id(2));
        mesh.have("carol", one, 5);
        mesh.want("bob", id(2), 6);
        mesh.want("bob", one, 7);
        expect(mesh.knows(one)).toBe(true);
        expect(mesh.publish(one, 8, "alice")).toBe(false);
        expect(mesh.seed(one)).toBe(false);
        expect(events).toEqual(["want alice 16"]);
        mesh.forget(one);
        mesh.have("alice", one, 9);
        expect(mesh.requested("alice", one)).toBe(true);
        expect(mesh.publish(one, 10, "alice")).toBe(true);
        expect(events).toHaveLength(4);
    });
    it("permits refetch after a policy change without replaying history or reviving stale requests", () => {
        const { events, mesh } = fixture();
        mesh.seed(one);
        mesh.have("bob", id(2), 0);
        mesh.suppress(id(2));
        mesh.suppress(id(3));
        mesh.have("carol", id(4), 1);
        mesh.restore();
        expect(mesh.knows(one)).toBe(true);
        expect(mesh.knows(id(2))).toBe(false);
        expect(mesh.knows(id(3))).toBe(false);
        expect(mesh.publish(id(2), 2, "bob")).toBe(false);
        expect(mesh.requested("carol", id(4))).toBe(true);
        expect(events).toEqual(["want bob 16", "want carol 16"]);
        mesh.have("alice", id(2), 3);
        expect(mesh.requested("alice", id(2))).toBe(true);
        mesh.suppress(id(2));
        mesh.want("bob", id(2), 4);
        expect(events).toHaveLength(3);
    });

    it("limits neighbors and outstanding offers, and leaves capacity for another supplier", () => {
        const { events, mesh } = fixture();
        mesh.setPeers([...Array.from({ length: 50 }, (_, i) => "p" + i)], 0);
        mesh.publish(id(0), 0);
        expect(events).toHaveLength(GOSSIP_PEERS);
        events.length = 0;
        for (let i = 1; i <= 100; i++) mesh.have("p1", id(i), 0);
        expect(events).toHaveLength(16);
        mesh.have("p2", id(101), 0);
        expect(mesh.requested("p2", id(101))).toBe(true);
        expect(events).toHaveLength(17);
    });

    it("keeps a bounded history window, owns ID bytes and limits duplicate sends", () => {
        const { mesh, events } = fixture();
        const mutable = id(0);
        mesh.seed(mutable);
        mutable.fill(255);
        expect(mesh.knows(id(0))).toBe(true);
        mesh.have("bob", new Uint8Array(17), 1);
        mesh.have("alice", new Uint8Array(15), 1);
        mesh.have("unknown", one, 1);
        mesh.want("unknown", id(0), 1);
        mesh.want("bob", id(1), 1);
        for (const t of [10, 20, 30, 3000, 6000]) mesh.want("alice", id(0), t);
        expect(events).toEqual(["data alice 16", "data alice 16"]);
        for (let i = 1; i <= 512; i++) mesh.seed(id(i));
        expect(mesh.knows(id(0))).toBe(false);
        expect(mesh.knows(id(1))).toBe(true);
        mesh.seed(id(0));
        mesh.want("alice", id(0), 7000);
        expect(events).toHaveLength(3);
    });
});

describe("room scale", () => {
    it("with an ideal online index, delivers one CID record among 10,000 online peers in 100,000 members without image bytes", () => {
        const report = broadcast(100000, 10000);
        expect(report).toMatchObject({
            registered: 100000,
            online: 10000,
            arrived: 10000,
            reached: 10000,
            requests: 9999,
            bodies: 9999,
            maxDownloads: 1,
            lost: 0,
        });
        expect(report.hops).toBeLessThanOrEqual(14);
        expect(report.maxDegree).toBeLessThanOrEqual(6);
        expect(report.inventory).toBeLessThanOrEqual(60000);
        expect(report.controlBytes).toBe((report.inventory + report.requests) * 30);
        expect(report.dataBytes).toBe(9999 * (45 + 256));
        expect(report.maxUpload).toBeLessThanOrEqual(7 * 30 + 6 * (45 + 256));
    });
    it("detects fragmentation with 16 random account attempts per node at 10% online", () => {
        const report = sampleRoom(16);
        expect(report.initial.components).toBeGreaterThan(1);
        expect(report.initial.unreachable).toBeGreaterThan(100);
        expect(report.initial.most).toBeLessThanOrEqual(16);
    });
    it("repairs a sampled network after 20% churn and broadcasts to its resulting component", () => {
        const { initial, churn, repair, delivery } = sampleRoom(128, 0x71931, true);
        for (const phase of [initial, repair]) {
            expect(phase.max).toBeLessThanOrEqual(GOSSIP_PEERS);
            expect(phase.most).toBeLessThanOrEqual(128);
            expect(phase.components).toBe(1);
            expect(phase.p95).toBeLessThan(64);
        }
        expect(churn.unreachable).toBeGreaterThanOrEqual(2000);
        expect(delivery).toMatchObject({
            registered: 100000,
            online: 10000,
            reached: repair.reached,
            arrived: 10000,
            maxDownloads: 1,
            bodies: 9999,
        });
        expect(delivery!.controlBytes).toBe(30 * (delivery!.requests + delivery!.inventory));
        expect(delivery!.dataBytes).toBe(9999 * (45 + 256));
    });
    it("routes around a withholding link and recovers from a lost request", () => {
        const report = broadcast(1000, 100, true);
        expect(report).toMatchObject({ reached: 100, arrived: 100, lost: 2, maxDownloads: 1, bodies: 100, requests: 101 });
    });
});
