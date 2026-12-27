// A Supervisor channel is shared by apps. Chat's signed introduction still
// identifies both devices and the actual certificates of this channel.
import { startPeer, type PeerPort } from "../peer";
import { type ChatPlugin, first, fromHex, toHex } from "../plugin";
import type { LivePeer, PeerEvent, PeerRoute } from "../supervisor-peer";
import { directMedia, type MediaDeps } from "./direct-media";
import { MAX_FRAME, fingerprintOf } from "./live";
import type { Rtc } from "./types";
import { roomController } from "../rooms/controller";
import { isRoomFrame, isHint } from "../rooms/wire";

type Plugin = Pick<ChatPlugin, "call" | "on">;
type Channel = { account: string; route: PeerRoute; open: boolean; cid: Uint8Array; early?: Uint8Array };
type Availability = "online" | "away" | "hidden";
const introduction = new Uint8Array(8);
export function channelKey(cid: Uint8Array) {
    if (cid.length !== 8) throw Error("Invalid channel identifier");
    return new DataView(cid.buffer, cid.byteOffset, 8).getBigUint64(0, true);
}
const quiet = () => {};
const fingerprint = (bytes: Uint8Array) => "a=fingerprint:sha-256 " + toHex(bytes).match(/../g)!.join(":") + "\r\n";
function packet(cid: Uint8Array, bytes: Uint8Array) {
    const payload = new Uint8Array(bytes.length + 8);
    payload.set(cid);
    payload.set(bytes, 8);
    return payload;
}
export function supervisedRtc(plugin: Plugin, peer: LivePeer, deps: MediaDeps & { openRoom?(name: string): void } = {}): Rtc {
    const publicRooms = roomController(plugin, peer);
    const listeners = new Set<() => void>();
    const notify = () => {
        for (const f of listeners) f();
    };
    let media: ReturnType<typeof directMedia> | undefined;
    const channels = new Map<bigint, Channel>();
    const availability = new Map<string, Availability>();
    const valid = (c: Channel) => channels.get(channelKey(c.cid)) === c;
    const close = (c: Channel) => {
        if (!valid(c)) return;
        channels.delete(channelKey(c.cid));
        void plugin.call(c.open ? "rtc_closed" : "rtc_failed", { cid: c.cid }).catch(quiet);
    };
    let active = false,
        generation = 0;
    const status = async (account: string) => {
        if (!active) return "hidden";
        const epoch = generation;
        const answer = await peer.status(account).catch(() => "hidden" as const);
        if (epoch !== generation || !active) return "hidden";
        availability.set(account, answer);
        await plugin.call("presence", { accounts: [{ account, online: answer === "online" }] });
        notify();
        return answer;
    };
    const start = (_client: unknown, user: string) => {
        active = true;
        const epoch = ++generation;
        const current = () => active && epoch === generation;
        // Clear the previous page's state before subscribing: present() may
        // immediately deliver an invitation that Home held while Chat was closed.
        const reset = plugin.call("intro_state", { up: true });
        const calls = directMedia(plugin, peer, deps, notify);
        media = calls;
        const out = new Map<string, Promise<void>>();
        let queued = 0;
        const write = (account: string, data: Uint8Array, instance?: string, kind: "data" | "message" = "data") => {
            // Do not retain unbounded attachment chunks when the receiver stalls.
            // Closing a saturated logical channel leaves fallback to the plugin.
            if (queued >= 4096) return Promise.reject(Error("Channel queue full"));
            ++queued;
            const prior = out.get(account) ?? Promise.resolve();
            const work = prior.then(() => {
                if (!current()) throw Error("Chat session ended");
                return peer.send(account, data, instance, kind);
            });
            const next = work.catch(quiet);
            out.set(account, next);
            void next.then(() => {
                --queued;
                if (out.get(account) === next) out.delete(account);
            });
            return work;
        };
        const open = async (c: Channel, description: string) => {
            if (!valid(c) || c.open) return;
            if (fingerprintOf(description) !== toHex(c.route.remote)) return close(c);
            c.open = true;
            await plugin.call("rtc_open", { cid: c.cid, fp_local: c.route.local, fp_remote: c.route.remote });
            if (c.early && valid(c)) {
                const early = c.early;
                delete c.early;
                await plugin.call("rtc_frame", { cid: c.cid, bytes: early });
            }
        };
        const begin = async (cid: Uint8Array, account: string, remote?: string) => {
            try {
                const instance = await plugin.call("rtc_instance", { cid });
                if (!current() || !instance) return;
                const route = await peer.connect(account, instance);
                if (!current()) return;
                if (route.instance !== instance || route.local.length !== 32 || route.remote.length !== 32)
                    throw Error("Invalid Supervisor binding");
                const c = { cid, account, route, open: false };
                channels.set(channelKey(cid), c);
                if (remote !== undefined && fingerprintOf(remote) !== toHex(route.remote)) return close(c);
                await plugin.call("rtc_local", { cid, sdp: fingerprint(route.local) });
                if (remote !== undefined) await open(c, remote);
            } catch {
                if (current()) {
                    channels.delete(channelKey(cid));
                    await plugin.call("rtc_failed", { cid }).catch(quiet);
                }
            }
        };
        let receiveIntro: Parameters<PeerPort["onMessage"]>[0] | undefined;
        const port: PeerPort = {
            present: async () => {
                await reset;
                if (current()) await peer.present();
            },
            onMessage(handler) {
                receiveIntro = handler;
                return () => {
                    receiveIntro = undefined;
                };
            },
            send: (account, data, instance) => write(account, packet(introduction, data), instance),
            call(account, data) {
                return { replies: write(account, packet(introduction, data)).then(() => []), close: quiet };
            },
        };
        const receive = async (e: PeerEvent) => {
            if (!current()) return;
            if (e.kind === "data" && (isRoomFrame(e.data) || isHint(e.data))) return publicRooms.receive(e);
            if (e.kind !== "data" && e.kind !== "message" && e.kind !== "receipt") return calls.receive(e);
            if (e.data.length <= 8 || e.data.length > MAX_FRAME + 8) return;
            const cid = e.data.subarray(0, 8),
                bytes = e.data.subarray(8);
            if (channelKey(cid) === 0n && e.kind === "data") return receiveIntro?.({ ...e, data: bytes });
            const c = channels.get(channelKey(cid));
            if (!c || c.account !== e.from || c.route.instance !== e.instance) return;
            // Supervisor is already connected. A remote signed hello can arrive
            // while the local plugin is still processing the binding response.
            if (!c.open) {
                if (e.kind === "data" && !c.early) c.early = bytes;
                return;
            }
            if (e.kind === "receipt") {
                if (bytes.length !== 32) return;
                return plugin.call("rtc_read", { cid, conv: bytes.subarray(0, 16), id: bytes.subarray(16) });
            }
            return plugin.call("rtc_frame", { cid, bytes });
        };
        const transmit =
            (kind: "data" | "message") =>
            ({ cid, bytes }: { cid: Uint8Array; bytes: Uint8Array }) => {
                const c = channels.get(channelKey(cid));
                if (!c?.open) return;
                void write(c.account, packet(cid, bytes), c.route.instance, kind).catch(() => close(c));
            };
        const stops = [
            publicRooms.start(user, deps.openRoom),
            peer.onMessage((e) => {
                void receive(e).catch(quiet);
            }),
            peer.onClose(({ account, instance }) => {
                for (const c of channels.values()) if (c.account === account && c.route.instance === instance) close(c);
                publicRooms.close(account, instance);
                calls.closed(account, instance);
                availability.delete(account);
                void plugin.call("presence", { accounts: [{ account, online: false }] }).catch(quiet);
                notify();
            }),
            plugin.on("rtc_offer", ({ cid, account }) => void begin(cid, account)),
            plugin.on("rtc_answer", ({ cid, account, sdp }) => void begin(cid, account, sdp)),
            plugin.on("rtc_accept", ({ cid, sdp }) => {
                const c = channels.get(channelKey(cid));
                if (c) void open(c, sdp).catch(() => close(c));
            }),
            plugin.on("rtc_send", transmit("data")),
            plugin.on("rtc_message", transmit("message")),
            plugin.on("rtc_close", ({ cid }) => {
                channels.delete(channelKey(cid));
            }),
            startPeer(plugin, port),
        ];
        void port
            .present()
            .then(async () => {
                if (!current()) return;
                const { edges } = await plugin.call("conversations", { page: first(12) });
                if (current())
                    for (const { node } of edges) if (!node.request && node.peer && node.peer !== user) void status(node.peer).catch(quiet);
            })
            .catch(quiet);
        return () => {
            if (!current()) return;
            active = false;
            ++generation;
            stops.forEach((f) => f());
            calls.close();
            media = undefined;
            channels.clear();
            availability.clear();
            peer.absent();
        };
    };
    return {
        rooms: publicRooms.rooms,
        start,
        startCall: (conv, video) => plugin.call("call_start", { conv, video }),
        accept: async (call) => {
            await plugin.call("call_accept", { call });
        },
        decline: async (call) => {
            await plugin.call("call_decline", { call });
        },
        hangup: async (call) => {
            await plugin.call("call_hangup", { call });
        },
        setMuted: (call, muted) => media?.enable(call, "audio", !muted),
        setCamera: (call, on) => media?.enable(call, "video", on),
        media: (call) => media?.media(call) ?? { muted: true, camera: false, route: null },
        attach: (call, element) => media?.attach(call, element) ?? quiet,
        route: () => null,
        subscribe(f) {
            listeners.add(f);
            return () => {
                listeners.delete(f);
            };
        },
        status,
        availability: (account) => availability.get(account) ?? "hidden",
        background: (op) =>
            peer.background(op, "Receive incoming call alerts while Chat is closed. No microphone or camera access is needed to ring."),
        async seen(account, conv, id) {
            const epoch = generation;
            if (!active || !(await peer.receipts(account)) || epoch !== generation) return false;
            // "open" is transport readiness. Chat's signed hello and proof must
            // also have completed before any receipt can identify a message.
            const verified = await plugin.call("channels", {});
            const c = [...channels.values()].find(
                (c) => c.account === account && c.open && verified.some((v) => channelKey(v.cid) === channelKey(c.cid) && v.account === account && v.verified),
            );
            if (!c || epoch !== generation) return false;
            const bytes = fromHex(conv + id);
            if (bytes.length !== 32) return false;
            await peer.send(account, packet(c.cid, bytes), c.route.instance, "receipt");
            return true;
        },
    };
}
