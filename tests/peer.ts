// PsiDE starts one copy in each user's frame. The Chat plugin signs introductions,
// verifies both DTLS fingerprints and decides when a message has been delivered.
// Only the page's peer and WebRTC adapters move bytes between the endpoints.
import { type PeerPort, startPeer } from "../ui/src/peer";
import { type ChatPlugin, type Events, type Methods, first, toHex } from "../ui/src/plugin";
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
        (await client.call("channels", {})).find((c) => c.account === account && c.verified && c.account !== user && c.via === "provider" && opened.has(c.cid));
    const messages = async (conv: string) => (await client.call("messages", { conv, page: first(10) })).edges.map(({ node }) => node);
    const incoming = (cid: string) => frames.get(cid) ?? 0;
    const checkpoint = new Map<string, number>();
    const totalFrames = () => [...frames.values()].reduce((n, value) => n + value, 0);
    let baseline = 0;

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
            const close = liveRtc({ peer: dock.peer }).start(client, user);
            stop = () => { close(); leave(); };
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
