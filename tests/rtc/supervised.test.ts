// The test doubles here exercise races that are hard to reproduce with real peers.
// tests/peer.users.json uses real WebRTC and separate plugin instances.
import { suite } from "../spec";
import { transport } from "../transport";
import { fromHex, type ChatPlugin } from "../../ui/src/plugin";
import type { LivePeer, PeerEvent } from "../../ui/src/supervisor-peer";
import { supervisedRtc } from "../../ui/src/rtc/supervised";
const { it, expect } = suite("rtc/supervised");
const tick = async () => {
    for (let i = 0; i < 30; i++) await Promise.resolve();
};
const instance = "12".repeat(8),
    cid = new Uint8Array(8).fill(0xcd),
    conv = "ab".repeat(16),
    id = "ef".repeat(16);
const local = fromHex("01".repeat(32)),
    remote = fromHex("02".repeat(32));
const sdp = (octet = "02") => "a=fingerprint:sha-256 " + Array(32).fill(octet).join(":") + "\r\n";
const offer = { cid, account: "bob", device: "de".repeat(16) };
function setup() {
    const payloads: Uint8Array[] = [];
    const called: { name: string; args: unknown }[] = [];
    const sent: { account: string; instance?: string; kind?: string }[] = [];
    const events = new Map<string, (args: unknown) => void>();
    let verified = true;
    let incoming: ((event: PeerEvent) => void) | undefined;
    let closed: ((event: { account: string; instance: string }) => void) | undefined;
    const plugin = {
        call: async (name: string, args: unknown) => {
            called.push({ name, args });
            if (name === "rtc_instance") return instance;
            if (name === "conversations") return { edges: [] };
            if (name === "channels") return [{ account: "bob", cid, verified }];
            if (name === "knocks_out") return [];
            return null;
        },
        on(name: string, f: (args: unknown) => void) {
            events.set(name, f);
            return () => events.delete(name);
        },
    } as unknown as ChatPlugin;
    let allow = false;
    const peer: LivePeer = {
        visibility: undefined,
        async retention() { return {status:"denied",retained:false}; },
        onRetention() { return () => {}; },
        onMentionOpen: () => () => {},
        async mention() {},
        async clearMention() {},
        absent() {},
        async present() {},
        async instance() {
            return instance;
        },
        async connect() {
            return { local, remote, instance };
        },
        async send(account, data, instance, kind) {
            payloads.push(data);
            sent.push({ account, instance, kind });
        },
        onMessage(f) {
            incoming = f;
            return () => {
                incoming = undefined;
            };
        },
        onClose(f) {
            closed = f;
            return () => {
                closed = undefined;
            };
        },
        async status() {
            return "hidden";
        },
        async receipts() {
            return allow;
        },
        async background() {
            return "ask";
        },
    };
    const rtc = supervisedRtc(plugin, peer);
    const stop = rtc.start(plugin, "alice");
    const emit = (event: string, args: unknown) => events.get(event)?.(args);
    const receive = (args: Partial<PeerEvent> = {}) =>
        incoming?.({ from: "bob", instance, kind: "data", call: "", data: Uint8Array.of(...cid, 0xbe, 0xef), ...args });
    const get = (name: string) => called.filter((c) => c.name === name).map((c) => c.args);
    const offerChannel = async () => {
        emit("rtc_offer", offer);
        await tick();
    };
    const connect = async () => {
        await offerChannel();
        emit("rtc_accept", { cid, sdp: sdp() });
        await tick();
    };
    return {
        rtc,
        stop,
        emit,
        receive,
        get,
        sent,
        payloads,
        offerChannel,
        connect,
        unverified: () => {
            verified = false;
        },
        allow: () => {
            allow = true;
        },
        close: () => closed?.({ account: "bob", instance }),
    };
}
it("passes the Supervisor fingerprints to the plugin and preserves an early hello", async () => {
    const x = setup();
    await x.offerChannel();
    x.receive();
    expect(x.get("rtc_frame")).toEqual([]);
    x.emit("rtc_accept", { cid, sdp: sdp() });
    await tick();
    expect(x.get("rtc_open")).toEqual([{ cid, fp_local: new Uint8Array([1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1,1]), fp_remote: new Uint8Array([2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2,2]) }]);
    expect(x.get("rtc_frame")).toEqual([{ cid, bytes: new Uint8Array([190,239]) }]);
    x.stop();
});
it("drops a wrong fingerprint even when the named sender is authentic", async () => {
    const x = setup();
    await x.offerChannel();
    x.emit("rtc_accept", { cid, sdp: sdp("03") });
    await tick();
    x.receive();
    expect(x.get("rtc_failed")).toEqual([{ cid }]);
    expect(x.get("rtc_frame")).toEqual([]);
    expect(x.get("rtc_open")).toEqual([]);
    x.stop();
});
it("discards frames on another account, instance, or closed channel", async () => {
    const x = setup();
    await x.connect();
    x.receive({ from: "carol" });
    x.receive({ instance: "ff".repeat(8) });
    x.close();
    x.receive();
    expect(x.get("rtc_frame")).toEqual([]);
    expect(x.get("rtc_closed")).toEqual([{ cid }]);
    x.stop();
});
it("enforces receipt access separately from delivery and skips closed channels", async () => {
    const x = setup();
    await x.connect();
    expect(await x.rtc.seen!("bob", conv, id)).toBe(false);
    expect(x.sent).toEqual([]);
    x.allow();
    expect(await x.rtc.seen!("bob", conv, id)).toBe(true);
    x.close();
    expect(await x.rtc.seen!("bob", conv, id)).toBe(false);
    expect(x.sent).toEqual([{ instance, account: "bob", kind: "receipt" }]);
    expect(x.payloads).toEqual([transport.receipt]);
    x.stop();
});
it("binds a receipt to the authenticated account and device", async () => {
    const x = setup();
    await x.connect();
    const data = transport.receipt;
    x.receive({ kind: "receipt", data, from: "carol" });
    x.receive({ kind: "receipt", data, instance: "ff".repeat(8) });
    x.receive({ kind: "receipt", data: data.subarray(1) });
    x.receive({ kind: "receipt", data });
    expect(x.get("rtc_read")).toEqual([{ cid, conv: fromHex(conv), id: fromHex(id) }]);
    x.stop();
});
it("keeps message notifications distinct from handshake and delivery frames", async () => {
    const x = setup();
    await x.connect();
    x.emit("rtc_send", { cid, bytes: Uint8Array.of(1, 2) });
    x.emit("rtc_message", { cid, bytes: new Uint8Array([202,254]) });
    await tick();
    expect(x.sent.map((s) => s.kind)).toEqual(["data", "message"]);
    expect(x.payloads[0]).toEqual(transport.channel);
    x.stop();
});
it("does not infer online status from a verified connection", async () => {
    const x = setup();
    await x.connect();
    expect(await x.rtc.status!("bob")).toBe("hidden");
    expect(x.get("presence")).toEqual([{ accounts: [{ account: "bob", online: false }] }]);
    x.stop();
});
it("removes every live listener when the account signs out", async () => {
    const x = setup();
    await x.connect();
    x.stop();
    x.receive();
    x.emit("rtc_send", { cid, bytes: Uint8Array.of(1, 2) });
    await tick();
    expect(x.get("rtc_frame")).toEqual([]);
    expect(x.sent).toEqual([]);
});

it("withholds reads until Chat authenticates the device even if Home permits the receipt", async () => {
    const x = setup();
    await x.connect();
    x.allow();
    x.unverified();
    expect(await x.rtc.seen!("bob", conv, id)).toBe(false);
    expect(x.sent).toEqual([]);
    x.stop();
});
