import { type CallLine, type ChatPlugin, fromHex } from "../plugin";
import type { LivePeer, LiveKind, PeerEvent } from "../supervisor-peer";
import { fingerprintOf, fitted, gathered, configOf, routeOf } from "./live";
import type { CallMedia, IceServers } from "./types";

type Client = Pick<ChatPlugin, "call" | "on">;
export type MediaDeps = {
    capture?(kind: "audio" | "video"): Promise<MediaStreamTrack>;
    play?(track: MediaStreamTrack): void;
    ice?(): Promise<IceServers>;
};
type Slot = {
    line: CallLine;
    peer: string;
    instance: string;
    pc?: RTCPeerConnection;
    timer?: ReturnType<typeof setTimeout>;
    stream: MediaStream;
    media: CallMedia;
    local: Map<string, MediaStreamTrack>;
    pending: Set<string>;
    busy: Promise<void>;
};
export function directMedia(client: Client, transport: LivePeer, deps: MediaDeps, notify: () => void) {
    let current: Slot | undefined;
    const mounts = new Map<string, HTMLElement>();
    const idle: CallMedia = { muted: true, camera: false, route: null };
    function mount(s: Slot) {
        const element = mounts.get(s.line.call);
        if (!element || !s.line.verified || !s.stream.getTracks().length) return;
        const player = document.createElement(s.line.video ? "video" : "audio");
        if (player instanceof HTMLVideoElement) player.playsInline = true;
        player.autoplay = true;
        player.srcObject = s.stream;
        element.replaceChildren(player);
        void player.play().catch(() => {
            player.controls = true;
        });
    }
    function stop() {
        const s = current;
        if (!s) return;
        current = undefined;
        clearTimeout(s.timer);
        s.pc?.close();
        for (const track of [...s.local.values(), ...s.stream.getTracks()]) track.stop();
        mounts.get(s.line.call)?.replaceChildren();
        notify();
    }
    async function fail(s: Slot) {
        if (current !== s) return;
        stop();
        await client.call("call_hangup", { call: s.line.call }).catch(() => {});
    }
    function state(line: CallLine) {
        const peer = line.peers[0];
        if (line.state === "ended") {
            if (current?.line.call === line.call) stop();
            return;
        }
        if (!peer) return;
        if (current?.line.call !== line.call) {
            stop();
            current = {
                line,
                peer: peer.account,
                instance: peer.cid,
                stream: new MediaStream(),
                media: { ...idle },
                local: new Map(),
                pending: new Set(),
                busy: Promise.resolve(),
            };
        }
        const s = current;
        s.line = line;
        if (peer.cid) s.instance = peer.cid;
        clearTimeout(s.timer);
        if (line.state === "active" && line.verified) mount(s);
        else s.timer = setTimeout(() => void fail(s), 40000);
        notify();
    }
    async function negotiate(s: Slot, kind: string, sdp: string) {
        const call = s.line.call,
            cid = s.instance;
        if (s.line.state !== "connecting") return;
        if (!s.pc) {
            if (kind === "answer") throw Error("Unexpected answer");
            const ice = await deps.ice?.().catch(() => undefined);
            if (current !== s) return;
            const pc = new RTCPeerConnection(ice ? configOf(ice) : { iceServers: [] });
            s.pc = pc;
            pc.onconnectionstatechange = () => {
                if (pc.connectionState === "failed" || pc.connectionState === "closed") void fail(s);
                if (pc.connectionState === "connected")
                    void routeOf(pc).then((route) => {
                        if (s !== current) return;
                        s.media.route = route;
                        notify();
                    });
            };
            pc.ontrack = ({ track }) => {
                if (current !== s) {
                    track.stop();
                    return;
                }
                s.stream.addTrack(track);
                if (s.line.verified) {
                    deps.play?.(track);
                    mount(s);
                }
            };
        }
        const pc = s.pc;
        if (kind === "start") {
            pc.addTransceiver("audio", { direction: "sendrecv" });
            if (s.line.video) pc.addTransceiver("video", { direction: "sendrecv" });
            await pc.setLocalDescription(await pc.createOffer());
        } else if (kind === "offer") {
            await pc.setRemoteDescription({ type: "offer", sdp });
            for (const transceiver of pc.getTransceivers()) {
                if (transceiver.receiver.track.kind !== "audio" && !s.line.video) throw Error("Unexpected video");
                transceiver.direction = "sendrecv";
            }
            await pc.setLocalDescription(await pc.createAnswer());
        } else if (kind === "answer") await pc.setRemoteDescription({ type: "answer", sdp });
        else throw Error("Unknown call negotiation");
        if (kind !== "answer") {
            await gathered(pc);
            if (current !== s) return;
            const value = pc.localDescription!;
            if (value.type !== "offer" && value.type !== "answer") throw Error("Unexpected session description");
            await client.call("call_sdp", { call, cid, kind: value.type, sdp: fitted(value.sdp), fp_local: new Uint8Array(), fp_remote: new Uint8Array() });
        }
        if (kind !== "start" && s === current) {
            const fp_local = fingerprintOf(pc.localDescription?.sdp),
                fp_remote = fingerprintOf(pc.remoteDescription?.sdp);
            if (!fp_local || !fp_remote) throw Error("Missing call identity");
            await client.call("call_sdp", { call, cid, kind: "bind", sdp: "", fp_local: fromHex(fp_local), fp_remote: fromHex(fp_remote) });
        }
    }
    async function capture(kind: "audio" | "video") {
        if (deps.capture) return deps.capture(kind);
        const stream = await navigator.mediaDevices.getUserMedia({ audio: kind === "audio", video: kind === "video" });
        return stream.getTracks()[0]!;
    }
    async function enable(call: string, kind: "audio" | "video", enabled: boolean) {
        const s = current;
        if (!s || call !== s.line.call || !s.line.verified || s.line.state !== "active" || (kind === "video" && !s.line.video)) return;
        const sender = s.pc?.getTransceivers().find((t) => t.receiver.track.kind === kind)?.sender;
        if (!sender || s.pending.has(kind)) return;
        s.pending.add(kind);
        try {
            const prior = s.local.get(kind);
            if (!enabled) {
                prior?.stop();
                s.local.delete(kind);
                await sender.replaceTrack(null);
            } else if (!prior) {
                const track = await capture(kind);
                if (s !== current) {
                    track.stop();
                    return;
                }
                try {
                    await sender.replaceTrack(track);
                } catch (e) {
                    track.stop();
                    throw e;
                }
                if (s !== current) {
                    track.stop();
                    return;
                }
                s.local.set(kind, track);
                track.onended = () => {
                    if (s === current) void enable(call, kind, false).catch(() => {});
                };
            }
        } finally {
            s.pending.delete(kind);
            s.media.muted = !s.local.has("audio");
            s.media.camera = s.local.has("video");
            notify();
        }
    }
    let sending = Promise.resolve();
    const stops = [
        client.on("call", (line) => {
            const tracks = current?.stream.getTracks() ?? [];
            state(line);
            if (line.verified && line.state === "active") for (const track of tracks) deps.play?.(track);
        }),
        client.on("call_sdp", ({ call, kind, sdp, cid }) => {
            const s = current;
            if (!s || s.line.call !== call || s.instance !== cid) return;
            s.busy = s.busy.then(() => negotiate(s, kind, sdp)).catch(() => fail(s));
        }),
        client.on("call_send", ({ to, instance, kind, data, token }) => {
            const s = current;
            sending = sending
                .then(async () => {
                    if (kind === "invite" && s) {
                        if (s !== current) return;
                        const route = await transport.connect(to);
                        if (s !== current) return;
                        s.instance = route.instance;
                    }
                    await transport.send(
                        to,
                        data,
                        instance || s?.instance || undefined,
                        kind as LiveKind,
                        kind === "signal" ? undefined : token,
                    );
                })
                .catch(() => {
                    if (s && s.line.call === token) return fail(s);
                });
        }),
    ];
    return {
        receive(event: PeerEvent) {
            const s = current;
            if (event.kind !== "invite" && s?.instance && s.instance !== event.instance) return;
            return client
                .call("call_in", {
                    from: event.from,
                    instance: event.instance,
                    token: event.call ?? "",
                    kind: event.kind,
                    data: event.data,
                })
                .catch(async (error) => {
                    if (s && s.peer === event.from && s.instance === event.instance && s.line.state === "connecting" && event.kind === "signal")
                        await fail(s);
                    throw error;
                });
        },
        closed(peer: string, instance: string) {
            if (current?.peer === peer && current.instance === instance) void fail(current);
        },
        close() {
            stops.forEach((f) => f());
            stop();
            mounts.clear();
        },
        media: (call: string) => (current?.line.call === call ? current.media : idle),
        attach(call: string, into: HTMLElement) {
            mounts.set(call, into);
            if (current?.line.call === call) mount(current);
            return () => {
                mounts.delete(call);
                into.replaceChildren();
            };
        },
        enable,
    };
}
