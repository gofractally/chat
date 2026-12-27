import {argumentsFor, viewResult, viewSignal, type Calls, type Signals} from "../ui/src/page";
import {compare} from "../ui/src/rooms/order";
import type { ChatPlugin, Events, Methods } from "../ui/src/plugin";
import { toHex, fromHex } from "../ui/src/plugin";
import { supervisorPeer } from "../ui/src/supervisor-peer";
import { supervisedRtc } from "../ui/src/rtc/supervised";
import { type RoomView } from "../ui/src/rooms/controller";
import { Kind, decodeFrame, decodeHint, IMAGE_LIMIT } from "../ui/src/rooms/wire";

type Frame = {
    user: string;
    dock: { live: MessagePort };
    plugin(method: string, args?: object): Promise<unknown>;
    onEvent(handle: (name: string, value: unknown) => void): () => void;
};
const room = "test-room";
const until = async (predicate: () => boolean, why: () => string) => {
    const stop = performance.now() + 14000;
    do {
        if (predicate()) return;
        await new Promise<void>((done) => setTimeout(done, 30));
    } while (performance.now() < stop);
    throw Error(why());
};
const denied = async (task: () => Promise<unknown>) => {
    try {
        await task();
        return false;
    } catch {
        return true;
    }
};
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
    const app = supervisedRtc(api, port);
    const ctrl = app.rooms!;
    let view: RoomView | undefined, close: (() => void) | undefined;
    const sent = new Map<number, number>(),
        received = new Map<number, number>();
    const count = (map: Map<number, number>, b: Uint8Array) => {
        const frame = decodeFrame(b) ?? decodeHint(b, tag);
        if (frame) map.set(frame.kind, (map.get(frame.kind) ?? 0) + 1);
    };
    const tag = new Uint8Array(await crypto.subtle.digest("SHA-256", new TextEncoder().encode(room))).slice(0, 8);
    const send = port.send.bind(port);
    port.send = (account, bytes, instance, kind, token) => {
        count(sent, bytes);
        return send(account, bytes, instance, kind, token);
    };
    let stop: (() => void) | undefined;
    const off = port.onMessage((e) => count(received, e.data));
    const describe = () =>
        user +
        ": " +
        (view?.error || "waiting") +
        " · peers=" +
        view?.peers +
        " posts=" +
        view?.posts.length +
        " loading=" +
        view?.loading +
        " frames=" +
        [...received].join("/");
    const find = (text: string) => view?.posts.find((p) => p.text === text);
    function picture(length: number) {
        const bytes = new Uint8Array(length);
        // A decodable 1×1 RGBA PNG. Put the padding in a private ancillary chunk.
        const data = new DataView(bytes.buffer);
        bytes.set([137, 80, 78, 71, 13, 10, 26, 10]);
        let at = 8;
        const chunk = (name: string, n: number, content: number[] = []) => {
            data.setUint32(at, n);
            const first = at + 4;
            bytes.set(new TextEncoder().encode(name), first);
            bytes.set(content, first + 4);
            at = first + 4 + n;
            let crc = -1;
            for (let i = first; i < at; i++) {
                crc ^= bytes[i]!;
                for (let b = 0; b < 8; b++) crc = (crc >>> 1) ^ (crc & 1 ? 0xedb88320 : 0);
            }
            data.setUint32(at, ~crc);
            at += 4;
        };
        chunk("IHDR", 13, [0, 0, 0, 1, 0, 0, 0, 1, 8, 6, 0, 0, 0]);
        chunk("paDd", length - 82);
        chunk("IDAT", 13, [8, 215, 99, 248, 207, 192, 240, 31, 0, 5, 0, 1, 255]);
        chunk("IEND", 0);
        return new File([bytes], "pixel.png", { type: "image/png" });
    }
    function report() {
        return {
            count: view?.posts.length,
            more: view?.more,
            unique: new Set(view?.posts.map((p) => p.id)).size,
            ordered: view?.posts.every(
                (p, i, all) =>
                    i === 0 ||
                    compare(p, all[i - 1]!) > 0,
            ),
            bounded: !!view && view.bytes <= 16 * 1024 * 1024,
            blocks: received.get(Kind.block) ?? 0,
            ranges: sent.get(Kind.range) ?? 0,
        };
    }
    return {
        async setup() {
            const seed = crypto.getRandomValues(new Uint8Array(32));
            try {
                await api.call("unlock", { seed });
            } finally {
                seed.fill(0);
            }
            const status = await api.call("publish_keys", {});
            stop = app.start(api, user);
            return { published: status.published };
        },
        async create() {
            await ctrl.create(room, "Open conversation", "A public room");
            return { created: (await ctrl.info(room))?.creator };
        },
        async browse() {
            const rows = await ctrl.list("test", false);
            return { listed: rows.edges.some((r) => r.node.name === room) };
        },
        async join() {
            await ctrl.join(room);
            const row = await ctrl.info(room);
            return { joined: row?.joined, members: row?.members };
        },
        async leave() {
            await ctrl.leave(room);
            return { joined: (await ctrl.info(room))?.joined };
        },
        async open() {
            view = undefined;
            close = ctrl.open(room, (v) => {
                view = v;
            });
            await until(() => !!view && !view.loading, describe);
            if ((view as RoomView | undefined)?.error) throw Error(describe());
            return report();
        },
        async linked({ min }: { min: number }) {
            await until(() => !!view && view.peers >= min && !view.loading, describe);
            return { connected: true };
        },
        async history({ n }: { n: number }) {
            await until(() => !!view && !view.loading && view.posts.length >= n, describe);
            return report();
        },
        async seed() {
            for (let i = 0; i < 27; i++) await ctrl.post("history " + i);
            return report();
        },
        async older() {
            await ctrl.older();
            return report();
        },
        async post({ text }: { text: string }) {
            await ctrl.post(text);
            return { sent: !!find(text) };
        },
        async arrived({ text }: { text: string }) {
            await until(() => !!find(text), describe);
            const p = find(text)!;
            return { author: p.author, idBytes: fromHex(p.id).length, image: p.image?.size ?? 0, blocks: received.get(Kind.block) ?? 0 };
        },
        async upload() {
            const large = await denied(() => ctrl.post("oversize", picture(IMAGE_LIMIT + 1)));
            await ctrl.post("pixel", picture(IMAGE_LIMIT));
            return { large, inline: find("pixel")?.bytes.length! >= IMAGE_LIMIT };
        },
        async load() {
            const p = find("pixel")!;
            const bytes = new Uint8Array(await (await ctrl.image(p)).arrayBuffer());
            const expected = new Uint8Array(await picture(IMAGE_LIMIT).arrayBuffer());
            return {
                matches: bytes.length === expected.length && bytes.every((b, i) => b === expected[i]),
                blocks: received.get(Kind.block) ?? 0,
            };
        },
        async policy({ images, slow }: { images: boolean; slow: number }) {
            await ctrl.policy(room, images, slow);
            const row = await ctrl.info(room);
            return { images: row?.images, slow: row?.slow };
        },
        async applied({ images, slow }: { images: boolean; slow: number }) {
            await until(() => !!view && view.images === images && view.slow === slow, describe);
            return { updated: true, hidden: !view?.posts.some((p) => p.image) };
        },
        async removed() {
            await until(() => !!view?.error && !view.peers && !view.posts.length, describe);
            return { closed: true };
        },
        async rejectedPolicy() {
            return { denied: await denied(() => ctrl.policy(room, false, 30)) };
        },
        async rejectedImage() {
            return { denied: await denied(() => ctrl.post("hidden", picture(128))) };
        },
        async rejectedFast() {
            return { denied: await denied(() => ctrl.post("too fast")) };
        },
        async rejectedPost() {
            return { denied: await denied(() => api.call("room_post", { room, text: new Uint8Array([65]), reply_to: null, image: null })) };
        },
        async mute({ account, muted }: { account: string; muted: boolean }) {
            await ctrl.mute(account, muted);
            return { muted: (await api.call("room_mutes", {})).includes(account), hidden: !view?.posts.some((p) => p.author === account) };
        },
        async tamper() {
            const post = view!.posts.find((p) => p.author !== user)!;
            const bytes = post.bytes.slice();
            bytes[bytes.length - 1] = bytes[bytes.length - 1]! ^ 1;
            const bad = await denied(() => api.call("room_remember", { room, from: post.author, bytes }));
            return { bad };
        },
        async ban({ account }: { account: string }) {
            await ctrl.ban(room, account, true);
            return { member: await api.call("room_eligible", { name: room, account }) };
        },
        async noJoin() {
            return { denied: await denied(() => ctrl.join(room)) };
        },
        check({ text }: { text: string }) {
            return { missing: !find(text), blocks: received.get(Kind.block) ?? 0, sends: sent.get(Kind.block) ?? 0 };
        },
        close() {
            close?.();
            off();
            stop?.();
            return null;
        },
    };
}
