import {argumentsFor, viewResult, viewSignal, type Calls, type Signals} from "../ui/src/page";
// A real WebRTC interruption is driven by the scenario's Supervisor online
// steps. Only the digest assertion below uses a test-specific data packet.
import { type ChatPlugin, type Events, type Methods, fromHex, toHex } from "../ui/src/plugin";
import { supervisorPeer } from "../ui/src/supervisor-peer";
import { roomController, type RoomView } from "../ui/src/rooms/controller";
import { createRoomMiner } from "../ui/src/rooms/work";
import { compare } from "../ui/src/rooms/order";
import { decodeFrame, Kind } from "../ui/src/rooms/wire";

type Frame = {
    user: string;
    dock: { live: MessagePort; visible(): boolean; onVisibility(f: (shown: boolean) => void): () => void };
    artifacts: ReadonlyMap<string, Uint8Array>;
    plugin(method: string, args?: object): Promise<unknown>;
    onEvent(handle: (name: string, value: unknown) => void): () => void;
};
const room = "garden",
    each = 6;
export default async function scenario({ user, plugin, onEvent, dock, artifacts }: Frame) {
    const api: Pick<ChatPlugin, "call" | "on"> = {
        async call<K extends keyof Methods>(method: K, args: Methods[K]["args"]) {
            return viewResult(method, await plugin(method, argumentsFor(method, args)) as Calls[K]["result"]);
        },
        on<K extends keyof Events>(event: K, handler: (e: Events[K]) => void) {
            return onEvent((n, v) => {
                if (n === event) handler(viewSignal<K>(v as Signals[K]));
            });
        },
    };
    const binary = artifacts.get("site/room-miner.wasm");
    if (!binary || artifacts.size !== 1) throw Error("Missing isolated miner");
    const port = supervisorPeer(dock.live, dock),
        app = roomController(api, port, () => createRoomMiner(binary));
    const ctrl = app.rooms;
    const neighbor = user === "alice" ? "bob" : "alice";
    let view: RoomView | undefined, stop: (() => void) | undefined, close: (() => void) | undefined;
    let remote = "",
        incoming = 0,
        batches = 0,
        resetCount = 0;
    const off = port.onMessage((e) => {
        incoming++;
        if (e.from === neighbor && e.data.length === 33 && e.data[0] === 255) remote = toHex(e.data.subarray(1));
        else {
            if (decodeFrame(e.data)?.kind === Kind.batch) batches++;
            app.receive(e);
        }
    });
    const end = port.onClose(({ account, instance }) => {
        resetCount++;
        app.close(account, instance);
    });
    async function until(check: () => boolean, what: string) {
        const limit = performance.now() + 12000;
        while (!check()) {
            if (view?.error) throw Error(user + " " + what + " " + view.error);
            if (performance.now() >= limit)
                throw Error(
                    user +
                        " waiting for " +
                        what +
                        " peers " +
                        view?.peers +
                        " posts " +
                        view?.posts.length +
                        " work " +
                        view?.work?.state +
                        " batches " +
                        batches +
                        " resets " +
                        resetCount,
                );
            await new Promise<void>((ok) => setTimeout(ok, 20));
        }
    }
    const prepared = () => until(() => view?.work?.state === "ready", "one computed reservation");
    async function open() {
        close = ctrl.open(room, (v) => {
            view = v;
        });
        await until(() => !!view && !view.loading, "room");
        if (view?.error) throw Error(view.error);
    }
    const lines = async () =>
        (await api.call("room_range", { room, before_ms: 0, before_tick: 0, before_id: new Uint8Array(), limit: 32 })).reverse();
    const thumbs = () => view?.posts[0]?.reactions?.find((g) => g.emoji === "👍")?.by.join(",");
    async function digest() {
        const posts = await lines();
        const ids = new Uint8Array(posts.length * 16);
        posts.forEach((post, i) => ids.set(fromHex(post.id), i * 16));
        return new Uint8Array(await crypto.subtle.digest("SHA-256", ids));
    }
    return {
        async setup() {
            const seed = crypto.getRandomValues(new Uint8Array(32));
            try {
                await api.call("unlock", { seed });
            } finally {
                seed.fill(0);
            }
            const { published } = await api.call("publish_keys", {});
            stop = app.start(user);
            await port.present();
            return { published };
        },
        async create() {
            await ctrl.create(room, "Garden", "Partition test");
            await ctrl.workPolicy(room, 1);
            await open();
            let refused = false;
            try {
                await api.call("room_post", { room, text: new TextEncoder().encode("unpaid"), reply_to: null, image: null });
            } catch {
                refused = true;
            }
            ctrl.prepare(true);
            await prepared();
            await ctrl.post("root");
            await prepared();
            const saved = view!.posts[0]!;
            let spent = false;
            try {
                await api.call("room_post_reserved", {
                    room,
                    text: new TextEncoder().encode("replay"),
                    reply_to: null,
                    image: null,
                    receipt: saved.receipt,
                });
            } catch {
                spent = true;
            }
            return { refused, spent, receipt: saved.receipt.length, target: view?.work?.target };
        },
        async join() {
            await ctrl.join(room);
            await open();
            await until(() => view?.posts.length === 1 && !view.loading, "signed root");
            ctrl.prepare(true);
            await prepared();
            return { root: view?.posts[0]?.text };
        },
        async burst() {
            await until(() => view?.peers === 0, "Supervisor disconnect");
            for (let i = 0; i < each; i++) {
                await prepared();
                await ctrl.post(user + i);
            }
            await prepared();
            const own = view!.posts;
            await ctrl.react(own[0]!, "👍", true);
            await prepared();
            await ctrl.react(own[0]!, "👍", true);
            if (thumbs() !== user || (await lines()).length !== each + 2) throw Error("Duplicate reaction or leaked account");
            return {
                isolated: own.length === each + 1 && own.slice(1).every((p) => p.author === user),
                linked: own
                    .slice(1)
                    .every(
                        (p, i) =>
                            p.parents.includes(own[i]!.id) &&
                            toHex(p.receipt.slice(17, 33)) === (i || user === "alice" ? own[i]!.id : "0".repeat(32)),
                    ),
                burst: own.at(-1)!.spent_at - own[1]!.spent_at < each,
            };
        },
        async reconnect() {
            await ctrl.refresh();
            await until(() => !!view?.peers, "reintroduction");
        },
        async recovered() {
            await until(() => view?.posts.length === 2 * each + 1 && thumbs() === "alice,bob" && !view.loading, "both branches");
            const tips = await api.call("room_tips", { room });
            const missing = await api.call("room_missing", { room, limit: 24 });
            return { twoTips: tips.length === 2, complete: !missing.length, batches: batches > 0 };
        },
        async merge() {
            const tips = await api.call("room_tips", { room });
            await prepared();
            await ctrl.post("merge", undefined, view!.posts[0]);
            const last = view!.posts.at(-1)!;
            return { parents: tips.length === 2 && tips.every((id) => last.parents.includes(id)), reply: last.reply_to === view!.posts[0]!.id };
        },
        async compare() {
            await until(() => view?.posts.length === 2 * each + 2, "merged message");
            const posts = await lines();
            const ids = posts.map((p) => p.id);
            const packet = new Uint8Array(33);
            packet[0] = 255;
            packet.set(await digest(), 1);
            await port.send(neighbor, packet);
            const tips = await api.call("room_tips", { room });
            return {
                unique: posts.length === 2 * each + 4 && new Set(ids).size === posts.length,
                causal: posts.every(
                    (p, i) => p.parents.every((id) => ids.includes(id) && ids.indexOf(id) < i) && (!i || compare(posts[i - 1]!, p) < 0),
                ),
                single: tips.length === 1 && tips[0] === ids.at(-1),
            };
        },
        async agree() {
            await until(() => !!remote, "remote order digest");
            return { same: remote === toHex(await digest()) };
        },
        async removeReaction() {
            await prepared();
            await ctrl.react(view!.posts[0]!, "👍", false);
        },
        async reaction() {
            await until(() => thumbs() === "alice", "reaction removal");
            return { accounts: thumbs(), posts: view?.posts.length };
        },
        async follow() {
            await ctrl.follow(room, true);
            return { following: ctrl.following(room) };
        },
        async hideRoom() {
            close?.();
            close = undefined;
            view = undefined;
            await until(() => !dock.visible(), "Home hidden");
        },
        async mention() {
            await prepared();
            await ctrl.post("bob@example.com @bobby");
            await prepared();
            await ctrl.post("Welcome @bob! @bob");
        },
        async moreMentions() {
            // A second burst after Home has presented the first notice must
            // update that same identity without a second audible alert.
            for (const text of ["Next item @bob", "@bob, all done"]) {
                await prepared();
                await ctrl.post(text);
            }
        },
        async badge({ count }: { count: number }) {
            await until(() => ctrl.unread(room) === count, count + " unread mentions");
            return { unread: await api.call("room_unread", { room }), following: ctrl.following(room) };
        },
        async restoreHidden() {
            // Discard the controller session. Only Home’s grant and the
            // device’s scoped plugin tables can restore a follow or badge.
            stop?.();
            if (ctrl.following(room) || ctrl.unread(room) || dock.visible()) throw Error("Expected a fresh hidden session");
            stop = app.start(user);
            await until(() => ctrl.following(room) && ctrl.unread(room) === 3, "restore hidden follow");
            return {followed: ctrl.following(room), unread: ctrl.unread(room)};
        },
        async readMention() {
            await until(dock.visible, "Chat visible");
            await open();
            await until(() => ctrl.unread(room) === 0 && view?.posts.at(-1)?.mentioned === true, "read mention");
            return { unread: await api.call("room_unread", { room }), highlighted: view!.posts.filter((p) => p.mentioned).length };
        },
        async revoked() {
            await until(() => !ctrl.following(room), "background revocation");
            let denied = false;
            try {
                await ctrl.follow(room, true);
            } catch {
                denied = true;
            }
            return { denied, following: ctrl.following(room) };
        },
        async sample({ posts }: { posts: number }) {
            const params = { name: new TextEncoder().encode(room), account: user, revision: 0, window: 0 };
            const snapshot = await api.call("room_work", params);
            await api.call("room_report_work", { name: room, bucket: Math.floor(snapshot.now / 30) - 1, posts });
            const { effort, revision } = await api.call("room_work", params);
            return { effort, revision };
        },
        async expiry({ age }: { age: number }) {
            await prepared();
            const first = view!.posts[0]!;
            const { now } = await api.call("room_work", { name: new TextEncoder().encode(room), account: user, revision: 0, window: 0 });
            if (now - first.spent_at !== age) throw Error("Unexpected chain age " + (now - first.spent_at));
            try {
                await ctrl.post("age " + age);
            } catch (e) {
                if (!String(e).includes("expired")) throw e;
                return { expired: true };
            }
            const b = view!.posts.at(-1)!.receipt;
            return { expired: false, paid: new DataView(b.buffer, b.byteOffset, b.length).getUint32(13, true) };
        },
        async outsider() {
            let denied = false;
            try {
                await api.call("room_work", { name: new TextEncoder().encode(room), account: user, revision: 0, window: 0 });
            } catch {
                denied = true;
            }
            return { incoming, denied };
        },
        close() {
            close?.();
            stop?.();
            off();
            end();
            port.absent();
        },
    };
}
