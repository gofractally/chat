// PsiDE starts one copy in each user's frame. The Chat plugin signs introductions,
// verifies both DTLS fingerprints and decides when a message has been delivered.
// Only the page's peer and WebRTC adapters move bytes between the endpoints.
import { type PeerPort, startPeer } from "../ui/src/peer";
import { type CallLine, type ChatPlugin, type Events, type Methods, first, toHex } from "../ui/src/plugin";
import { type LivePeer, OPEN_MS, liveRtc } from "../ui/src/rtc/live";

type Frame = {
    user: string;
    dock: { peer: PeerPort & LivePeer };
    plugin(method: string, args?: object): Promise<unknown>;
    onEvent(handle: (name: string, value: unknown) => void): () => void;
};
type Peer = { account: string };
type Text = Peer & { text: string };

export default async function chat({ user, dock, plugin, onEvent }: Frame) {
    const threads = new Map<string, string>();
    const frames = new Map<string, number>();
    const opened = new Set<string>();
    let introductions = 0;
    let fault = "";
    let stop: (() => void) | undefined;

    // Observe the same callbacks as a normal page. Never retain a seed, SDP or frame payload.
    const client: Pick<ChatPlugin, "call" | "on"> = {
        async call<K extends keyof Methods>(method: K, args: Methods[K]["args"]) {
            if (method === "peer_in") introductions++;
            if ("cid" in args && typeof args.cid === "string") {
                if (method === "rtc_frame") frames.set(args.cid, (frames.get(args.cid) ?? 0) + 1);
                if (method === "rtc_open") opened.add(args.cid);
                if (method === "rtc_failed" || method === "rtc_closed") fault = method;
            }
            try {
                return (await plugin(method, args)) as Methods[K]["result"];
            } catch (error) {
                fault = method + " failed";
                throw error;
            }
        },
        on<K extends keyof Events>(event: K, receive: (args: Events[K]) => void) {
            return onEvent((name, value) => {
                if (name === event) receive(value as Events[K]);
            });
        },
    };

    const until = async <T>(what: string, inspect: () => Promise<T | undefined>): Promise<T> => {
        const deadline = performance.now() + OPEN_MS;
        do {
            if (fault) throw new Error(user + " · " + fault + " while waiting for " + what);
            const value = await inspect();
            if (value !== undefined) return value;
            await new Promise<void>((resolve) => setTimeout(resolve, 40));
        } while (performance.now() < deadline);
        throw new Error(user + " timed out waiting for " + what + " (" + introductions + " introductions, " + opened.size + " opened)");
    };
    const thread = (account: string) => {
        const conv = threads.get(account);
        if (!conv) throw new Error(user + " has no conversation with " + account);
        return conv;
    };
    const verified = async (account: string) =>
        (await client.call("channels", {})).find((c) => c.account === account && c.verified && !c.own && c.via === "provider" && opened.has(c.cid));
    const messages = async (conv: string) => (await client.call("messages", { conv, page: first(10) })).edges.map(({ node }) => node);
    const incoming = (cid: string) => frames.get(cid) ?? 0;
    const checkpoint = new Map<string, number>();
    const totalFrames = () => [...frames.values()].reduce((n, value) => n + value, 0);
    let baseline = 0;

    // Each frame owns its own test tone and moving canvas. Device capture is never used.
    // Use Chat's production media adapter, SDP, call events and signed negotiation.
    let current: CallLine | undefined;
    const tracks: MediaStreamTrack[] = [];
    const pcs = new Set<RTCPeerConnection>();
    const cleanup: (() => void)[] = [];
    let rings = 0;
    // The runner's frame.audio gesture enables Web Audio, with no device permission.
    const frequency = (who: string) => who === "alice" ? 440 : who === "bob" ? 660 : 880;
    let context: AudioContext | undefined;
    const toneTrack = () => {
        const hz = frequency(user);
        const ctx = context = new AudioContext();
        const out = ctx.createMediaStreamDestination();
        const tone = ctx.createOscillator();
        tone.frequency.value = hz;
        tone.connect(out);
        tone.start();
        void ctx.resume().catch(() => { /* declined before resume */ });
        cleanup.push(() => { tone.stop(); void ctx.close(); });
        return out.stream.getAudioTracks()[0]!;
    };
    const rtc = liveRtc({peer: dock.peer, media: {
        allowed: () => true,
        make(config) {
            const pc = new RTCPeerConnection(config);
            pcs.add(pc);
            return pc;
        },
        devices: {
            enumerateDevices: async () => [],
            async getUserMedia(args) {
                const stream = new MediaStream();
                if (args?.audio) stream.addTrack(toneTrack());
                if (args?.video) {
                    const canvas = document.createElement("canvas");
                    canvas.width = 160;
                    canvas.height = 100;
                    const ctx = canvas.getContext("2d")!;
                    let i = 0;
                    const draw = () => {
                        ctx.fillStyle = user === "alice" ? "#853" : "#048";
                        ctx.fillRect(0,0,160,100);
                        ctx.fillStyle = "#fff";
                        ctx.fillRect((i++ * 7) % 144,16,16,68);
                    };
                    draw();
                    const timer = setInterval(draw, 55);
                    stream.addTrack(canvas.captureStream(16).getVideoTracks()[0]!);
                    cleanup.push(() => clearInterval(timer));
                }
                tracks.push(...stream.getTracks());
                return stream;
            }
        }
    }});
    const capture = () => tracks.filter((t) => t.readyState === "live").length;
    const line = (state: CallLine["state"]) => until(state, async () => current?.state === state ? current : undefined);
    const release = () => cleanup.splice(0).forEach((done) => done());

    return {
        async provision() {
            const bytes = crypto.getRandomValues(new Uint8Array(32));
            try {
                await client.call("unlock", { seed: toHex(bytes) });
            } finally {
                bytes.fill(0);
            }
            const { user, unlocked, published } = await client.call("publish_keys", {});
            return { user, unlocked, published };
        },
        start() {
            if (stop) throw new Error("Chat already started");
            const leave = startPeer(client, dock.peer);
            const off = client.on("call", ({info}) => {
                if (info.state === "ringing-in" && current?.call !== info.call) rings++;
                current = info;
            });
            const close = rtc.start(client, user);
            stop = () => { close(); leave(); off(); release(); };
            return null;
        },
        async ready() {
            return until("the peer introducer", async () => {
                const { introducer } = await client.call("status", {});
                if (introducer === "provider") return { introducer };
            });
        },
        async open({ account }: Peer) {
            threads.set(account, await client.call("open_dm", { account }));
            return null;
        },
        async connect({ account }: Peer) {
            const conv = thread(account);
            // Opening the conversation requests a direct connection once both accounts know each other.
            await client.call("conversation", { conv });
            const channel = await until("a verified channel to " + account, () => verified(account));
            const { direct } = await client.call("conversation", { conv });
            checkpoint.set(channel.cid, incoming(channel.cid));
            return { account: channel.account, verified: channel.verified, via: channel.via, direct };
        },
        async dial({account, video}: Peer & {video: boolean}) {
            current = undefined;
            await rtc.startCall(thread(account), video);
            return { capture: capture() };
        },
        async ringing() {
            const call = await line("ringing-in");
            return { from: call.from, video: call.video, capture: capture() };
        },
        async answer({video}: {video: boolean}) {
            await rtc.accept((await line("ringing-in")).call, video);
            return { capture: capture() };
        },
        async decline() {
            await rtc.decline((await line("ringing-in")).call);
            return { capture: capture() };
        },
        async playing({account, video}: Peer & {video: boolean}) {
            const id = (await line("active")).call;
            const ctx = context;
            if (!ctx) throw Error("Missing local test audio context");
            const analyser = ctx.createAnalyser();
            analyser.fftSize = 2048;
            analyser.smoothingTimeConstant = 0;
            const bins = new Float32Array(analyser.frequencyBinCount);
            let source: MediaStreamAudioSourceNode | undefined;
            const player = new Audio();
            player.muted = true;
            try {
                return await until("verified media from " + account, async () => {
                    if (current?.call !== id || !current.verified) return;
                    const remote = rtc.media(id).remote.find(r => r.account === account);
                    if (!remote) return;
                    const active = [...pcs].find(pc => pc.connectionState === "connected" &&
                        pc.getReceivers().some(r => remote.stream.getTracks().includes(r.track)));
                    if (!active) return;
                    const stats = await active.getStats();
                    let audio = false, decoded = false;
                    stats.forEach(row => {
                        if (row.type !== "inbound-rtp" || row.bytesReceived <= 0 || row.packetsReceived <= 2) return;
                        const kind = row.kind ?? row.mediaType;
                        if (kind === "audio") audio = true;
                        if (kind === "video" && row.framesDecoded > 0) decoded = true;
                    });
                    if (!audio || (video && !decoded)) return;
                    if (!source) {
                        player.srcObject = remote.stream;
                        await player.play();
                        source = ctx.createMediaStreamSource(remote.stream);
                        source.connect(analyser);
                    }
                    analyser.getFloatFrequencyData(bins);
                    const peak = Math.max(...bins);
                    const hz = bins.indexOf(peak) * ctx.sampleRate / analyser.fftSize;
                    if (peak > -55 && Math.abs(hz - frequency(account)) < 45)
                        return { verified: true, audio, video: decoded };
                });
            } finally {
                source?.disconnect();
                player.pause();
                player.srcObject = null;
            }
        },
        async mute({on}: {on: boolean}) {
            const id = (await line("active")).call;
            rtc.setMuted(id, on);
            return { muted: rtc.media(id).muted };
        },
        async hangup() {
            await rtc.hangup((await line("active")).call);
        },
        async released() {
            await line("ended");
            await until("closed media", async () => !capture() &&
                [...pcs].every(pc => pc.signalingState === "closed") ? true : undefined);
            release();
            pcs.clear();
            return { capture: capture(), closed: true };
        },
        uninvolved() {
            return { rings, sources: tracks.length, connections: pcs.size };
        },
        async send({ account, text }: Text) {
            const conv = thread(account);
            const channel = await verified(account);
            if (!channel) throw new Error("No verified WebRTC channel to " + account);
            const before = incoming(channel.cid);
            const id = await client.call("send_text", { conv, text, reply_to: null, attachments: [] });
            return until("a delivery receipt from " + account, async () => {
                const sent = (await messages(conv)).find((line) => line.id === id && line.mine);
                if (sent?.state === "delivered") {
                    const count = incoming(channel.cid);
                    checkpoint.set(channel.cid, count);
                    return { state: sent.state, frame: count > before };
                }
            });
        },
        async received({ account, text }: Text) {
            const channel = await verified(account);
            if (!channel) throw new Error("No verified WebRTC channel from " + account);
            const lines = await messages(thread(account));
            const matches = lines.filter((line) => !line.mine && line.kind === "text" && line.from === account && line.text === text);
            return { matches: matches.length, frame: incoming(channel.cid) > (checkpoint.get(channel.cid) ?? Infinity), total: lines.length };
        },
        watch() {
            introductions = 0;
            baseline = totalFrames();
            return null;
        },
        async activity() {
            const { edges } = await client.call("conversations", { page: first(10) });
            return {
                introductions,
                frames: totalFrames() - baseline,
                peers: edges.filter(({ node }) => node.peer && node.peer !== user).length,
                channels: (await client.call("channels", {})).length,
            };
        },
        close() {
            stop?.();
            stop = undefined;
            return null;
        },
    };
}
