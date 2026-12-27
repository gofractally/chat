import {channelKey} from "../ui/src/rtc/supervised";
import {argumentsFor, viewResult, viewSignal, type Calls, type Signals} from "../ui/src/page";
// PsiDE starts one copy in each user's frame. The Chat plugin signs introductions,
// verifies both DTLS fingerprints and decides when a message has been delivered.
// Only the page's peer and WebRTC adapters move bytes between the endpoints.
import { supervisorPeer } from "../ui/src/supervisor-peer";
import { supervisedRtc } from "../ui/src/rtc/supervised";
import { type CallLine, type ChatPlugin, type Events, type Methods, first, toHex } from "../ui/src/plugin";
import { OPEN_MS } from "../ui/src/rtc/live";

type Frame = {
    user: string;
    dock: { live: MessagePort };
    plugin(method: string, args?: object): Promise<unknown>;
    onEvent(handle: (name: string, value: unknown) => void): () => void;
};
type Peer = { account: string };
type Text = Peer & { text: string };

export default async function chat({ user, dock, plugin, onEvent }: Frame) {
    const threads = new Map<string, string>();
    const frames = new Map<bigint, number>();
    const opened = new Set<bigint>();
    let introductions = 0;
    let fault = "";
    let stop: (() => void) | undefined;

    // Observe the same callbacks as a normal page. Never retain a seed, SDP or frame payload.
    const client: Pick<ChatPlugin, "call" | "on"> = {
        async call<K extends keyof Methods>(method: K, args: Methods[K]["args"]) {
            if (method === "peer_in") introductions++;
            if ("cid" in args && args.cid instanceof Uint8Array) {
                if (method === "rtc_frame") frames.set(channelKey(args.cid), (frames.get(channelKey(args.cid)) ?? 0) + 1);
                if (method === "rtc_open") opened.add(channelKey(args.cid));
                if (method === "rtc_failed" || method === "rtc_closed") fault = method;
            }
            try {
                return viewResult(method, await plugin(method, argumentsFor(method, args)) as Calls[K]["result"]);
            } catch (error) {
                fault = method + " failed";
                throw error;
            }
        },
        on<K extends keyof Events>(event: K, receive: (args: Events[K]) => void) {
            return onEvent((name, value) => {
                if (name === event) receive(viewSignal<K>(value as Signals[K]));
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
        (await client.call("channels", {})).find(
            (c) => c.account === account && c.verified && c.account !== user && c.via === "provider" && opened.has(channelKey(c.cid)),
        );
    const messages = async (conv: string) => (await client.call("messages", { conv, page: first(10) })).edges.map(({ node }) => node);
    const incoming = (cid: Uint8Array) => frames.get(channelKey(cid)) ?? 0;
    const checkpoint = new Map<bigint, number>();
    const totalFrames = () => [...frames.values()].reduce((n, value) => n + value, 0);
    let baseline = 0;

    const transport = supervisorPeer(dock.live);
    const sources: MediaStreamTrack[] = [];
    let context: AudioContext | undefined;
    let remote: MediaStreamTrack | undefined;
    let tracks = 0;
    const tones: Record<string, number> = { alice: 540, bob: 980 };
    const rtc = supervisedRtc(client, transport, {
        async capture(kind) {
            if (kind !== "audio" || !context || !tones[user]) throw Error("No test audio source");
            await until("audio context", async () => (context?.state === "running" ? true : undefined));
            const output = context.createMediaStreamDestination();
            const oscillator = context.createOscillator();
            oscillator.frequency.value = tones[user]!;
            oscillator.connect(output);
            oscillator.start();
            const track = output.stream.getAudioTracks()[0]!;
            sources.push(track);
            return track;
        },
        play(track) {
            remote = track;
            tracks++;
        },
    });
    let current: CallLine | undefined;
    const unsub = client.on("call", (line) => {
        current = line;
    });
    const waitCall = (state: string) => until("a " + state + " call", async () => (current?.state === state ? current : undefined));
    return {
        async provision() {
            const bytes = crypto.getRandomValues(new Uint8Array(32));
            try {
                await client.call("unlock", { seed: bytes });
            } finally {
                bytes.fill(0);
            }
            const { user, unlocked, published } = await client.call("publish_keys", {});
            return { user, unlocked, published };
        },
        start() {
            if (stop) throw new Error("Chat already started");
            stop = rtc.start(client, user);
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
            checkpoint.set(channelKey(channel.cid), incoming(channel.cid));
            return { account: channel.account, verified: channel.verified, via: channel.via, direct };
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
                    checkpoint.set(channelKey(channel.cid), count);
                    return { state: sent.state, frame: count > before };
                }
            });
        },
        async received({ account, text }: Text) {
            const channel = await verified(account);
            if (!channel) throw new Error("No verified WebRTC channel from " + account);
            const lines = await messages(thread(account));
            const matches = lines.filter((line) => !line.mine && line.kind === "text" && line.from === account && line.text === text);
            return { matches: matches.length, frame: incoming(channel.cid) > (checkpoint.get(channelKey(channel.cid)) ?? Infinity), total: lines.length };
        },
        async presence({ account }: Peer) {
            return { status: await rtc.status!(account) };
        },
        async blocked({ account }: Peer) {
            try {
                await transport.connect(account);
                return { denied: false };
            } catch {
                return { denied: true };
            }
        },
        async read({ account }: Peer) {
            const conv = thread(account);
            const line = (await messages(conv)).find((m) => !m.mine && m.from === account);
            if (!line) throw Error("No received message");
            await client.call("mark_read", { conv });
            return { sent: await rtc.seen!(account, conv, line.id) };
        },
        async state({ account, text, expected }: Text & { expected: string }) {
            const conv = thread(account);
            const line = await until("message " + expected, async () =>
                (await messages(conv)).find((m) => m.mine && m.text === text && m.state === expected),
            );
            return { state: line.state };
        },
        async invite({ account }: Peer) {
            await rtc.startCall(thread(account), false);
            return { captures: sources.length };
        },
        async incoming() {
            const call = await waitCall("ringing-in");
            return { from: call.from, captures: sources.length, tracks };
        },
        async accept() {
            const line = await waitCall("ringing-in");
            await rtc.accept(line.call);
        },
        async decline() {
            const line = await waitCall("ringing-in");
            await rtc.decline(line.call);
        },
        async active() {
            const line = await waitCall("active");
            return { verified: line.verified, muted: rtc.media(line.call).muted, captures: sources.length };
        },
        async enable() {
            context ??= new AudioContext();
            void context.resume();
            const id = (await waitCall("active")).call;
            await rtc.setMuted(id, false);
            return { captures: sources.length, muted: rtc.media(id).muted };
        },
        async hear({ account }: Peer) {
            const ctx = context;
            if (!ctx) throw Error("Enable audio first");
            await until("a remote audio track", async () => (remote?.readyState === "live" ? true : undefined));
            const stream = new MediaStream([remote!]);
            const source = ctx.createMediaStreamSource(stream);
            const silent = new Audio();
            silent.muted = true;
            silent.srcObject = stream;
            await silent.play();
            const analyser = ctx.createAnalyser();
            analyser.fftSize = 2048;
            analyser.smoothingTimeConstant = 0;
            const bins = new Float32Array(analyser.frequencyBinCount);
            const hz = ctx.sampleRate / analyser.fftSize;
            source.connect(analyser);
            try {
                await until("decoded " + account + " audio", async () => {
                    analyser.getFloatFrequencyData(bins);
                    const peak = Math.max(...bins);
                    return peak > -55 && Math.abs(bins.indexOf(peak) * hz - tones[account]!) < 45 ? true : undefined;
                });
                return { decoded: true, tracks };
            } finally {
                source.disconnect();
                silent.pause();
                silent.srcObject = null;
            }
        },
        async mute() {
            const id = (await waitCall("active")).call;
            await rtc.setMuted(id, true);
            return { stopped: sources.every((s) => s.readyState === "ended"), muted: rtc.media(id).muted };
        },
        async hangup() {
            await rtc.hangup((await waitCall("active")).call);
        },
        async ended() {
            const line = await waitCall("ended");
            return { reason: line.reason, stopped: sources.every((s) => s.readyState === "ended") };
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
                captures: sources.length,
                tracks,
                calls: current ? 1 : 0,
                frames: totalFrames() - baseline,
                peers: edges.filter(({ node }) => node.peer && node.peer !== user).length,
                channels: (await client.call("channels", {})).length,
            };
        },
        suspend() {
            stop?.();
            stop = undefined;
        },
        close() {
            stop?.();
            unsub();
            void context?.close();
            stop = undefined;
            return null;
        },
    };
}
