import {argumentsFor, viewResult, viewSignal, type Calls, type Signals} from "../ui/src/page";
// One Supervisor link carries two room memberships. Inspect both boundaries:
// a room filtered out by Chat after delivery is already a privacy failure.
import { type ChatPlugin, type Events, type Methods, fromHex, toHex } from "../ui/src/plugin";
import { supervisorPeer, type PeerRoute } from "../ui/src/supervisor-peer";
import { supervisedRtc } from "../ui/src/rtc/supervised";
import type { RoomView } from "../ui/src/rooms/controller";
import { Kind, decodeFrame, decodeHint, encodeFrame, encodeHint, isHint, isRoomFrame, joinBytes, range, readLines } from "../ui/src/rooms/wire";

type Frame = {
    user: string;
    dock: { live: MessagePort };
    plugin(method: string, args?: object): Promise<unknown>;
    onEvent(handle: (name: string, value: unknown) => void): () => void;
};
type Packet = { out: boolean; peer: string; instance?: string; room: string; kind: number; body: Uint8Array };
type Color = "red" | "blue";
type Room = { room: Color };
const equal = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((v, i) => b[i] === v);
const contains = (bytes: Uint8Array, key: Uint8Array) => bytes.some((b, i) => b === key[0] && equal(bytes.subarray(i, i + key.length), key));
const tag = async (name: Color) => new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(name))).slice(0, 8);
// Different 1x1 PNGs make a block fetched from the wrong room observable.
function pixel(room: Color) {
    const rgb = room === "red" ? [248, 207, 192, 0, 0, 3, 1, 1, 0, 201, 254, 146, 239] : [96, 96, 248, 15, 0, 1, 3, 1, 0, 8, 137, 194, 236];
    const signature = [137, 80, 78, 71, 13, 10, 26, 10];
    const header = [0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 1, 0, 0, 0, 1, 8, 2, 0, 0, 0, 144, 119, 83, 222];
    const data = [0, 0, 0, 12, 73, 68, 65, 84, 120, 156, 99, ...rgb];
    const end = [0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130];
    return Uint8Array.of(...signature, ...header, ...data, ...end);
}

export default async function exercise({ user, plugin, onEvent, dock }: Frame) {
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
    const port = supervisorPeer(dock.live);
    const send = port.send.bind(port);
    const tags = { red: await tag("red"), blue: await tag("blue") };
    const packets: Packet[] = [];
    let unreadable = 0;
    function observe(out: boolean, peer: string, bytes: Uint8Array, instance?: string) {
        const frame = decodeFrame(bytes);
        if (frame) return void packets.push({ out, peer, instance, ...frame });
        for (const room of ["red", "blue"] as const) {
            const hint = decodeHint(bytes, tags[room]);
            if (hint) return void packets.push({ out, peer, instance, room, kind: hint.kind, body: hint.body });
        }
        if (isRoomFrame(bytes) || isHint(bytes)) unreadable++;
    }
    // Registered before supervisedRtc starts. Record even rejected outgoing attempts.
    const off = port.onMessage((e) => observe(false, e.from, e.data, e.instance));
    port.send = (account, bytes, instance, kind, token) => {
        observe(true, account, bytes, instance);
        return send(account, bytes, instance, kind, token);
    };
    const app = supervisedRtc(api, port);
    const ctrl = app.rooms!;
    let stop: (() => void) | undefined, close: (() => void) | undefined, view: RoomView | undefined;
    let active: Color | undefined, firstRoute: PeerRoute | undefined;
    const marks = new Map<Color, number>();
    const find = (text: string) => view?.posts.find((p) => p.text === text);
    async function until(check: () => boolean, what: string) {
        const deadline = performance.now() + 14000;
        while (!check()) {
            if (performance.now() >= deadline) {
                const recent = packets.slice(-10).map((p) => (p.out ? ">" : "<") + p.peer + "/" + p.room + "/" + p.kind);
                throw Error(user + " waiting for " + what + " in " + active + " " + (view?.error || "") + " " + recent.join(" "));
            }
            await new Promise<void>((done) => setTimeout(done, 25));
        }
    }
    function detach() {
        close?.();
        close = undefined;
        active = undefined;
        view = undefined;
    }
    async function open(room: Color) {
        if (active === room) return;
        detach();
        active = room;
        close = ctrl.open(room, (next) => {
            view = next;
        });
        await until(() => !!view && !view.loading, "room open");
        if (view?.error) throw Error(view.error);
        ctrl.keep(room, true);
        if (!ctrl.kept(room)) throw Error("Room was not retained");
    }
    const incoming = (peer: string, room: Color, kind: number) =>
        packets.filter((p) => !p.out && p.peer === peer && p.room === room && p.kind === kind);
    return {
        async setup() {
            const seed = crypto.getRandomValues(new Uint8Array(32));
            try {
                await api.call("unlock", { seed });
            } finally {
                seed.fill(0);
            }
            const { published } = await api.call("publish_keys", {});
            stop = app.start(api, user);
            return { published };
        },
        async create({ room }: Room) {
            await ctrl.create(room, room + " room", "Relay test");
            await open(room);
            await ctrl.post(room + " archive");
            return { seeded: !!find(room + " archive"), kept: ctrl.kept(room) };
        },
        async join({ room }: Room) {
            await ctrl.join(room);
            await open(room);
            const peer = user === "bob" ? "alice" : "bob";
            await until(() => !!find(room + " archive") && !view?.loading, "history from " + peer);
            return {
                author: find(room + " archive")?.author,
                history: incoming(peer, room, Kind.batch).length > 0,
                index: incoming(peer, room, Kind.index).length > 0,
                kept: ctrl.kept(room),
            };
        },
        async route() {
            const route = await port.connect("alice");
            const first = (firstRoute ??= route);
            const bound = (room: Color) => incoming("alice", room, Kind.batch).some((p) => p.instance === first.instance);
            return {
                red: bound("red"),
                blue: bound("blue"),
                shared:
                    first.local.length === 32 &&
                    first.remote.length === 32 &&
                    route.instance === first.instance &&
                    equal(route.local, first.local) &&
                    equal(route.remote, first.remote),
                both: ctrl.kept("red") && ctrl.kept("blue"),
            };
        },
        async post({ room, text, image }: Room & { text: string; image?: boolean }) {
            await open(room);
            await ctrl.post(text, image ? new File([pixel(room)], room + ".png", { type: "image/png" }) : undefined);
            // Let outstanding membership checks and the Supervisor route complete
            // before asserting the absence of post-leave hints on the wire.
            if (marks.has(room)) {
                await ctrl.info(room);
                await port.status("bob");
            }
            return { sent: !!find(text) };
        },
        async arrived({ text, author }: { text: string; author: string }) {
            await until(() => !!find(text), text);
            return { verified: find(text)?.author === author && find(text)?.room === active };
        },
        async load({ room }: Room) {
            const text = room + " live";
            await until(() => !!find(text), text);
            const post = find(text)!;
            const id = fromHex(post.id);
            const received = (kind: number) => incoming("bob", room, kind).some((p) => equal(p.body.subarray(0, 16), id));
            const image = new Uint8Array(await (await ctrl.image(post)).arrayBuffer());
            return {
                author: post.author,
                hinted: received(Kind.have),
                data: received(Kind.data),
                block: received(Kind.block),
                matches: equal(image, pixel(room)),
            };
        },
        async sparseThread() {
            // Seed an older post and unrelated history only in the local plugin.
            // Advertise just the reply, as if the reader joined later.
            const seed = (text: string) =>
                api.call("room_post", { room: "blue", text: new TextEncoder().encode(text), image: null, reply_to: null });
            const parent = await seed("original before joining");
            await seed("unrelated intervening text");
            await ctrl.post("blue thread reply", undefined, parent);
            return { signed: find("blue thread reply")?.reply_to === parent.id };
        },
        async followThread() {
            await until(() => !!find("blue thread reply"), "reply without original");
            const reply = find("blue thread reply")!;
            const id = fromHex(reply.reply_to!);
            const absent = !(await api.call("room_get", { room: "blue", id }));
            const mark = packets.length;
            const loaded = await ctrl.fetchReply(reply);
            const fetched = packets.slice(mark);
            return {
                absent,
                loaded,
                verified: find("original before joining")?.id === reply.reply_to && find("original before joining")?.author === "bob",
                requests: fetched.filter((p) => p.out && p.kind === Kind.reference && equal(p.body, id)).length,
                originals: fetched.filter((p) => !p.out && p.kind === Kind.original).length,
                ranges: fetched.filter((p) => p.kind === Kind.range || p.kind === Kind.batch).length,
                unrelated: !!find("unrelated intervening text"),
            };
        },
        async forge() {
            // Carol has an authenticated red channel to Bob. A guessed blue name
            // and tag must not elicit a welcome, fetch, image reply or history.
            const red = incoming("bob", "red", Kind.data)[0]!;
            const id = red.body.slice(0, 16);
            for (const bytes of [
                encodeFrame(Kind.hello, "blue", new Uint8Array()),
                encodeHint(Kind.have, tags.blue, id),
                encodeFrame(Kind.range, "blue", range(0, new Uint8Array(16))),
                encodeFrame(Kind.reference, "blue", id),
                encodeFrame(Kind.image, "blue", joinBytes(id, Uint8Array.of(1))),
            ])
                await send("bob", bytes, red.instance, "data");
            await ctrl.latest();
            const parent = find("red live")!;
            await ctrl.post("red reply", undefined, parent);
            return { sent: find("red reply")?.reply_to === parent.id };
        },
        async reply() {
            await until(() => !!find("red reply"), "Carol's reply through Bob");
            const parent = find("red live")!,
                reply = find("red reply")!;
            const id = fromHex(parent.id);
            const data = incoming("bob", "red", Kind.data).find((p) => equal(p.body.subarray(0, 16), fromHex(reply.id)));
            if (!data) throw Error("Missing reply on the live channel");
            return {
                author: reply.author,
                sameParent: reply.reply_to === parent.id,
                idBytes: id.length,
                reference: contains(data.body, id),
                copied:
                    contains(data.body, parent.bytes) ||
                    contains(data.body, new TextEncoder().encode(parent.text)) ||
                    contains(data.body, pixel("red")),
            };
        },
        async rejectPluginReference() {
            // Bypass the controller. The sender's plugin must independently
            // resolve the reference in the requested room before signing.
            const parent = find("red live");
            if (!parent || parent.room !== "red") throw Error("Missing red parent");
            const text = new TextEncoder().encode("invalid plugin reply");
            try {
                await api.call("room_post", { room: "blue", text, reply_to: parent.id, image: null });
                return { rejected: false };
            } catch {
                return { rejected: true };
            }
        },
        async rejectCrossRoomReply() {
            const parent = find("red live");
            if (!parent) throw Error("Missing red parent");
            await open("blue");
            const mark = packets.length;
            const denied = async (room: Color) => {
                try {
                    await ctrl.post("invalid cross-room reply", undefined, { ...parent, room });
                    return false;
                } catch {
                    return true;
                }
            };
            return {
                rejected: await denied("red"),
                relabeled: await denied("blue"),
                created: !!find("invalid cross-room reply"),
                advertised: packets.slice(mark).some((p) => p.out && p.kind === Kind.have),
            };
        },
        async probes() {
            await until(() => incoming("carol", "blue", Kind.image).length > 0, "five cross-room probes");
            const link = incoming("carol", "red", Kind.range)[0]!.instance;
            const forged = packets.filter((p) => !p.out && p.peer === "carol" && p.room === "blue");
            return {
                delivered: [Kind.hello, Kind.have, Kind.range, Kind.reference, Kind.image].every((kind) =>
                    forged.some((p) => p.kind === kind && p.instance === link),
                ),
                replies: packets.filter((p) => p.out && p.peer === "carol" && p.room === "blue").length,
            };
        },
        relay({ room }: Room) {
            // A wrong-room ID under the *right* outer tag is still a leak.
            const peer = room === "red" ? "carol" : "other";
            const other = room === "red" ? "blue" : "red";
            const ids = incoming("alice", other, Kind.have).map((p) => p.body);
            for (const { body } of incoming("alice", other, Kind.index)) {
                for (let i = 29; i < body.length; i += 16) ids.push(body.subarray(i, i + 16));
            }
            const archive = incoming("alice", other, Kind.batch).flatMap((p) => readLines(p.body));
            const lines = incoming("alice", other, Kind.data).map((p) => p.body.subarray(16));
            const forbidden = [...ids, ...archive, ...lines, pixel(other)];
            const out = packets.filter((p) => p.out && p.peer === peer);
            return {
                controls: ids.length >= 2 && archive.length > 0 && lines.length > 0,
                relayed: [Kind.index, Kind.batch, Kind.have, Kind.data, Kind.block].every((kind) => out.some((p) => p.kind === kind)),
                foreignFrames: out.filter((p) => p.room !== room).length,
                foreignBodies: out.filter((p) => forbidden.some((key) => contains(p.body, key))).length,
                unreadable,
            };
        },
        async leave() {
            if (active !== "blue") throw Error("Bob should still be viewing blue");
            await ctrl.leave("red");
            marks.set("red", packets.length);
            return { joined: (await ctrl.info("red"))?.joined, red: ctrl.kept("red"), blue: ctrl.kept("blue"), peers: view?.peers };
        },
        async optOut() {
            detach();
            ctrl.keep("blue", false);
            marks.set("blue", packets.length);
            return { joined: (await ctrl.info("blue"))?.joined, kept: ctrl.kept("blue") };
        },
        async goodbye({ room }: Room) {
            await until(() => incoming("bob", room, Kind.goodbye).length > 0, "Bob leaving " + room);
            marks.set(room, packets.length);
            return { left: true };
        },
        quiet({ room }: Room) {
            const start = marks.get(room);
            if (start === undefined) throw Error("Missing disconnect checkpoint");
            const after = packets.slice(start).filter((p) => p.room === room && (user === "bob" || p.peer === "bob"));
            return { frames: after.length, hints: after.filter((p) => p.kind === Kind.have || p.kind === Kind.want).length };
        },
        isolation({ room }: Room) {
            const inbound = packets.filter((p) => !p.out);
            const other = inbound.filter((p) => p.room !== room);
            return {
                unreadable,
                handshake: inbound.some((p) => p.kind === Kind.hello || p.kind === Kind.welcome),
                onlyBob: inbound.every((p) => p.peer === "bob"),
                foreignFrames: other.length,
                foreignHints: other.filter((p) => p.kind === Kind.have || p.kind === Kind.want).length,
                foreignPosts: view?.posts.filter((p) => p.room !== room || p.text === "red after leave" || p.text === "blue after opt-out")
                    .length,
            };
        },
        close() {
            detach();
            off();
            stop?.();
            return null;
        },
    };
}
