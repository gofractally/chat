import { reservations, type WorkStatus } from "./reservations";
import type { RoomMiner } from "./work";
import { compare } from "./order";
import { messages } from "./reactions";
import { REACTIONS } from "./emoji";
import { discovery, routeCheck } from "./discovery";
import { type ChatPlugin, type Room, type RoomPost, type Connection, fromHex, toHex } from "../plugin";
import type { LivePeer, PeerEvent } from "../supervisor-peer";
import { createGossip, GOSSIP_PEERS } from "./gossip";
import {
    Kind,
    PAGE,
    IMAGE_LIMIT,
    decodeFrame,
    encodeFrame,
    joinBytes,
    range,
    readRange,
    packLines,
    readLines,
    encodeHint,
    decodeHint,
} from "./wire";

export type RoomView = {
    posts: RoomPost[];
    peers: number;
    bytes: number;
    more: boolean;
    error: string;
    loading: boolean;
    muted: string[];
    kept?: boolean;
    detached?: boolean;
    images: boolean;
    slow: number;
    work?: WorkStatus;
};
export interface RoomController {
    subscribe(callback: () => void): () => void;
    revision(): number;
    unread(room: string): number;
    following(room: string): boolean;
    follow(room: string, enabled: boolean): Promise<void>;
    list(prefix: string, mine: boolean, after?: string): Promise<Connection<Room>>;
    info(name: string): Promise<Room | null>;
    create(name: string, title: string, description: string): Promise<void>;
    join(name: string): Promise<void>;
    leave(name: string): Promise<void>;
    ban(name: string, account: string, banned: boolean): Promise<void>;
    workPolicy(name: string, target: number): Promise<void>;
    prepare(on: boolean): void;
    report(on: boolean): void;
    policy(name: string, images: boolean, slow: number): Promise<void>;
    mute(account: string, muted: boolean): Promise<void>;
    keep(name: string, enabled: boolean): void;
    kept(name: string): boolean;
    open(name: string, change: (view: RoomView) => void): () => void;
    refresh(): Promise<void>;
    latest(): Promise<void>;
    older(): Promise<void>;
    react(post: RoomPost, emoji: string, on: boolean): Promise<void>;
    post(text: string, image?: File, replyTo?: RoomPost): Promise<void>;
    fetchReply(post: RoomPost): Promise<boolean>;
    image(post: RoomPost): Promise<Blob>;
}

type Plugin = Pick<ChatPlugin, "call" | "on">;
const none = new Uint8Array();
const blank = () => new Uint8Array(16);
const time = () => performance.now();
const sha = async (bytes: Uint8Array) => new Uint8Array(await crypto.subtle.digest("SHA-256", bytes.slice()));
const same = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((v, i) => b[i] === v);
const fail = (message: string) => Error(message);

const cursor = (post?: RoomPost) => (post ? range(Number(post.at_ms), fromHex(post.id), post.tick) : range(0, blank()));
const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e));
const nowPage = () => ({ posts: [], bytes: 0, peers: 0, more: false, loading: true, error: "", muted: [], images: false, slow: 0 }) as RoomView;
const MAX_DIALS = 4;
function mediaType(b: Uint8Array) {
    if (b.length < 12 || b.length > IMAGE_LIMIT) return "";
    if (b[0] === 255 && b[1] === 216 && b[2] === 255) return "image/jpeg";
    if ([137, 80, 78, 71, 13, 10, 26, 10].every((v, i) => b[i] === v)) return "image/png";
    if (String.fromCharCode(...b.subarray(0, 4), ...b.subarray(8, 12)) === "RIFFWEBP") return "image/webp";
    return "";
}
async function describe(bytes: Uint8Array, mime: string) {
    if (!mime || mime !== mediaType(bytes)) throw fail("Choose a PNG, JPEG or WebP image up to 256 KiB.");
    return { cid: joinBytes(Uint8Array.of(1, 85, 18, 32), await sha(bytes)), size: bytes.length, mime };
}

type Link = {
    instance: string;
    queued: number;
    work: Promise<void>;
    offered: Set<string>;
    boundary?: Uint8Array;
    checkAt?: number;
    referenceAt?: number;
    tipsSeen?: boolean;
};
type Repair = { last?: RoomPost; more?: boolean };
type PagePull = {
    repair?: Repair;
    useful: boolean;
    account: string;
    boundary: Uint8Array;
    requested?: Set<string>;
    done: () => void;
    more: boolean;
};
type BlockPull = { account: string; done: (bytes?: Uint8Array) => void };

function stream(
    room: string,
    user: string,
    api: Plugin,
    port: LivePeer,
    directory: ReturnType<typeof discovery>,
    initialView: (v: RoomView) => void,
    revoked: () => void,
    miner?: () => RoomMiner,
) {
    let change: typeof initialView | undefined = initialView;
    let unbind: (() => void) | undefined;
    const member = routeCheck(api, room);
    const view = nowPage();
    const peers = new Map<string, Link>(),
        dialing = new Set<string>(),
        pending = new Set<string>();
    const storage = new Map<string, RoomPost>();
    const sources = new Map<string, string>();
    const muted = new Set<string>();
    const blocks = new Map<string, BlockPull>();
    let lookup: (BlockPull & { id: string }) | undefined;
    let following = false;
    let stopped = false,
        ready = false,
        cutoff: RoomPost | undefined,
        hasRange = false;
    let tag: Uint8Array = none,
        job: PagePull | undefined;
    let alarm: ReturnType<typeof setTimeout> | undefined;
    let cursorGeneration = 0;
    let admitted = 0;
    let awake = true;
    const usable = () => !stopped && awake && ready;
    const allowed = (p: RoomPost) => p.room === room && !muted.has(p.author) && (!p.image || view.images);
    const eligible = (account: string) => api.call("room_eligible", { name: room, account });
    function emit() {
        if (stopped || !change) return;
        view.peers = peers.size;
        view.muted = [...muted].sort();
        view.posts = messages(Array.from(storage.values()).filter(allowed));
        change({ ...view });
    }
    const problem = (e: unknown) => {
        view.error = errorText(e);
        emit();
    };
    const work = reservations(
        api,
        room,
        user,
        (s) => {
            view.work = s;
            if (ready) emit();
        },
        problem,
        miner,
    );
    const requireOpen = () => {
        if (!usable()) throw fail("Open this room before continuing.");
    };
    function retry() {
        clearTimeout(alarm);
        if (stopped || !awake) return;
        const due = mesh.next();
        if (due !== undefined)
            alarm = setTimeout(
                () => {
                    mesh.tick(time());
                    retry();
                },
                Math.max(1, due - time()),
            );
    }
    async function send(account: string, kind: number, body: Uint8Array = none) {
        const peer = peers.get(account);
        if (!peer || !usable()) throw fail("Peer disconnected");
        // Check inventory IDs as well as payloads. Goodbye carries no IDs
        // or content and only tears down a previously established link.
        if (kind !== Kind.goodbye && !(await permitted(account, peer))) throw fail("Room link expired");
        if (peers.get(account) !== peer || !usable()) throw fail("Peer disconnected");
        const frame = kind === Kind.have || kind === Kind.want ? encodeHint(kind, tag, body) : encodeFrame(kind, room, body);
        await port.send(account, frame, peer.instance, "data");
    }
    function hint(account: string, kind: number, id: Uint8Array) {
        void send(account, kind, id).catch(() => {
            if (kind === Kind.want && usable()) {
                mesh.reject(account, id, time());
                retry();
            }
        });
    }
    async function get(id: Uint8Array) {
        const p = await api.call("room_get", { room, id });
        return p && allowed(p) ? p : null;
    }
    // A live route authenticates the device. Membership can change while data is in flight.
    async function permitted(account: string, peer?: Link) {
        if (!peer || peers.get(account) !== peer || !usable() || muted.has(account)) return false;
        const ok = await member(account);
        if (!ok && peers.get(account) === peer) {
            void send(account, Kind.goodbye).catch(() => {});
            disconnect(account, peer.instance);
        }
        return ok && usable() && peers.get(account) === peer && !muted.has(account);
    }
    async function serve(account: string, id: Uint8Array) {
        const link = peers.get(account);
        const p = await get(id);
        if (p && link && peers.get(account) === link && allowed(p)) await send(account, Kind.data, joinBytes(id, p.bytes));
    }
    const mesh = createGossip({
        send: (account, op, id) => hint(account, op === "have" ? Kind.have : Kind.want, id),
        serve: (account, id) => {
            void serve(account, id).catch(() => {});
        },
    });
    function linkChange() {
        if (!usable()) return;
        mesh.setPeers([...peers.keys()], time());
        retry();
        emit();
    }
    function disconnect(account: string, instance?: string) {
        const link = peers.get(account);
        if (!link || (instance && instance !== link.instance)) return;
        peers.delete(account);
        directory.release(room, account);
        if (!peers.size) {
            hasRange = false;
            work.disconnected();
        }
        if (job?.account === account) job.done();
        if (lookup?.account === account) lookup.done();
        for (const request of blocks.values()) if (request.account === account) request.done();
        linkChange();
    }
    async function count() {
        view.bytes = Number(await api.call("room_usage", {}));
    }
    function keep(post: RoomPost, source?: string, backfill = false) {
        if (!usable() || !allowed(post)) return;
        if (view.detached && !backfill) return;
        if (source) {
            sources.set(post.id, source);
            if (sources.size > 512) sources.delete(sources.keys().next().value!);
        }
        if (!change) return;
        storage.set(post.id, post);
        if (storage.size > 512) {
            const ordered = Array.from(storage.values()).sort(compare);
            const removed = backfill ? ordered[ordered.length - 1]! : ordered[0]!;
            if (backfill) view.detached = true;
            else {
                cutoff = ordered[1];
                view.more = true;
            }
            storage.delete(removed.id);
            sources.delete(removed.id);
        }
    }
    function forget(account: string) {
        for (const [id, p] of storage)
            if (p.author === account) {
                storage.delete(id);
                sources.delete(id);
                mesh.suppress(fromHex(id));
                blocks.get(id)?.done();
            }
        emit();
    }
    async function accept(account: string, bytes: Uint8Array, requested: (p: RoomPost) => boolean, backfill = false) {
        const link = peers.get(account);
        const post = await api.call("room_verify", { room, from: account, bytes });
        if (!usable() || !link || peers.get(account) !== link || !requested(post)) return;
        if (!allowed(post)) {
            mesh.suppress(fromHex(post.id));
            return;
        }
        const received = await work.verify(post, !backfill);
        if (!usable() || peers.get(account) !== link || !allowed(post)) return;
        const saved = await api.call(backfill ? "room_remember" : "room_remember_live", { room, from: account, bytes });
        if (!usable() || peers.get(account) !== link || !allowed(saved)) return;
        if (!backfill && received !== undefined) work.observe(saved, received);
        keep(saved, account, backfill);
        return saved;
    }
    async function localPage(boundary: Uint8Array) {
        const params = readRange(boundary);
        const posts = await api.call("room_range", { room, ...params, limit: PAGE + 1 });
        const latest = posts.slice(0, PAGE);
        for (const p of latest) {
            if (!allowed(p)) continue;
            mesh.seed(fromHex(p.id));
            keep(p, undefined, !!params.before_ms);
        }
        view.more = posts.length > PAGE;
        if (latest.length) cutoff = latest.at(-1);
        await count();
        emit();
    }
    function pull(account: string, boundary: Uint8Array, repair?: Repair): Promise<boolean> {
        return new Promise((resolve) => {
            const stop = setTimeout(() => done(), 6000);
            function done() {
                clearTimeout(stop);
                const success = job?.done === done && job.useful;
                if (job?.done === done) job = undefined;
                resolve(success);
            }
            job = { account, boundary, done, repair, more: false, useful: false };
            void send(account, Kind.range, boundary).catch(done);
        });
    }
    async function page(boundary: Uint8Array, remote = true) {
        if (!usable()) return;
        const generation = ++cursorGeneration;
        job?.done();
        view.loading = true;
        view.error = "";
        emit();
        try {
            await localPage(boundary);
            if (stopped || generation !== cursorGeneration) return;
            if (remote && peers.size) {
                hasRange = true;
                // A newly connected member may have no history. Try one other source.
                let useful = false;
                for (const neighbor of [...peers.keys()].slice(0, 2)) {
                    useful = await pull(neighbor, boundary);
                    if (!usable() || generation !== cursorGeneration) return;
                    if (useful) break;
                }
                if (!useful && !storage.size) hasRange = false;
                if (!usable() || generation !== cursorGeneration) return;
                const more = view.more;
                await localPage(boundary);
                view.more ||= more;
            }
        } finally {
            if (generation === cursorGeneration) {
                view.loading = false;
                emit();
            }
        }
    }
    async function offerRange(account: string, peer: Link, body: Uint8Array) {
        const entries = await api.call("room_range", { room, ...readRange(body), limit: PAGE + 1 });
        const ids = entries
            .slice(0, PAGE)
            .filter(allowed)
            .map((p) => p.id);
        if (peers.get(account) !== peer) return;
        peer.boundary = body.slice();
        peer.offered = new Set(ids);
        const out = new Uint8Array(29 + 16 * ids.length);
        out.set(body);
        out[28] = entries.length > PAGE ? 1 : 0;
        ids.forEach((id, i) => out.set(fromHex(id), 29 + 16 * i));
        await send(account, Kind.index, out);
    }
    async function index(account: string, body: Uint8Array) {
        const active = job;
        if (active?.account !== account || active.requested || !same(active.boundary, body.subarray(0, 28)) || body[28]! > 1) return;
        // The hidden view drops rendered rows. Consult the plugin’s bounded
        // local window before asking another device for any missing bodies.
        const local =
            !change && active.repair
                ? new Set((await api.call("room_range", { room, ...readRange(active.boundary), limit: PAGE })).map((p) => p.id))
                : undefined;
        if (active !== job || !usable()) return;
        const wanted = new Set<string>();
        for (let i = 29; i < body.length; i += 16) {
            const id = body.subarray(i, i + 16),
                key = toHex(id);
            if (!storage.has(key) && !local?.has(key)) wanted.add(key);
        }
        active.requested = wanted;
        active.more = !!body[28];
        if (active.repair) active.repair.more = active.more && wanted.size === PAGE;
        else view.more ||= active.more;
        if (!wanted.size) {
            active.useful = body.length > 29;
            return active.done();
        }
        const out = new Uint8Array(16 * wanted.size);
        let i = 0;
        for (const id of wanted) out.set(fromHex(id), 16 * i++);
        await send(account, Kind.request, out);
    }
    async function offerBatch(account: string, peer: Link, body: Uint8Array) {
        if (!peer.boundary) return;
        const wanted = new Set<string>();
        for (let i = 0; i < body.length; i += 16) {
            const id = toHex(body.subarray(i, i + 16));
            if (!peer.offered.delete(id)) return;
            wanted.add(id);
        }
        // Read the offered window again in a single projection, including current author policy.
        const entries = await api.call("room_range", { room, ...readRange(peer.boundary), limit: PAGE + 1 });
        peer.boundary = undefined;
        if (peers.get(account) !== peer) return;
        const lines = entries.filter((p) => wanted.has(p.id) && allowed(p)).map((p) => p.bytes);
        if (lines.length) await send(account, Kind.batch, packLines(lines));
    }
    async function batch(account: string, body: Uint8Array) {
        const active = job;
        if (active?.account !== account || !active.requested) return;
        const boundary = readRange(active.boundary);
        try {
            for (const bytes of readLines(body)) {
                if (job !== active || !usable()) return;
                const p = await accept(
                    account,
                    bytes,
                    (p) => {
                        if (!active.requested?.delete(p.id)) return false;
                        return (
                            !boundary.before_ms ||
                            compare(p, { at_ms: boundary.before_ms, tick: boundary.before_tick, id: toHex(boundary.before_id) }) < 0
                        );
                    },
                    true,
                ).catch(() => undefined);
                if (p) {
                    active.useful = true;
                    if (active.repair) {
                        if (!active.repair.last || compare(p, active.repair.last) < 0) active.repair.last = p;
                        mesh.publish(fromHex(p.id), time());
                    } else mesh.seed(fromHex(p.id));
                }
            }
        } finally {
            active.done();
        }
    }
    // Follow exactly one signed edge. Never expand an untrusted reference
    // into a recursive search or advance the chronological history cursor.
    async function fetchReply(post: RoomPost): Promise<boolean> {
        if (following || !change || !usable() || !post.reply_to || !allowed(post)) return false;
        const original = post.reply_to,
            id = fromHex(original);
        const child = storage.get(post.id);
        if (!child || child.reply_to !== original || child.id === original || !same(child.bytes, post.bytes)) return false;
        const listener = change,
            generation = cursorGeneration;
        const current = () =>
            usable() && change === listener && generation === cursorGeneration && storage.get(child.id) === child && allowed(child);
        following = true;
        try {
            let found = await get(id);
            // Try the sender and the relay first. Each neighbor answers from
            // its own bounded store, with no requests on behalf of others.
            const candidates = new Set([child.author, sources.get(child.id), ...peers.keys()]);
            let attempts = 0;
            for (const account of candidates) {
                if (found || attempts >= 3 || !current()) break;
                if (!account || !peers.has(account)) continue;
                attempts++;
                const link = peers.get(account);
                const bytes = await new Promise<Uint8Array | undefined>((resolve) => {
                    const timer = setTimeout(() => done(), 1800);
                    function done(value?: Uint8Array) {
                        clearTimeout(timer);
                        if (lookup?.done === done) lookup = undefined;
                        resolve(value);
                    }
                    lookup = { id: original, account, done };
                    void send(account, Kind.reference, id).catch(() => done());
                });
                if (!bytes || !current() || !(await permitted(account, link))) continue;
                try {
                    const response = await api.call("room_verify", { room, from: account, bytes });
                    if (response.id !== original || !allowed(response) || !current() || peers.get(account) !== link) continue;
                    await work.verify(response, false);
                    if (!current() || peers.get(account) !== link) continue;
                    found = await api.call("room_remember", { room, from: account, bytes });
                } catch {
                    continue;
                }
            }
            if (!found || !current() || found.id !== original || !allowed(found)) return false;
            keep(found, undefined, true);
            emit();
            return storage.has(original);
        } finally {
            following = false;
        }
    }
    async function readImage(post: RoomPost, hops = 16, except = ""): Promise<Uint8Array> {
        const key = { room, id: fromHex(post.id) },
            image = post.image;
        if (!image || !allowed(post)) throw fail("This image is unavailable.");
        const local = await api.call("room_image", key);
        if (local) return local;
        if (!hops || blocks.has(post.id) || blocks.size >= 4) throw fail("No copy available here.");
        const first = sources.get(post.id);
        const choices = except ? [first] : [post.author, first, ...peers.keys()];
        for (const account of new Set(choices)) {
            if (!account || account === except || !peers.has(account) || !usable() || !allowed(post)) continue;
            const link = peers.get(account);
            const bytes = await new Promise<Uint8Array | undefined>((resolve) => {
                const timer = setTimeout(() => done(), 6000);
                function done(found?: Uint8Array) {
                    clearTimeout(timer);
                    if (blocks.get(post.id)?.done === done) blocks.delete(post.id);
                    resolve(found);
                }
                blocks.set(post.id, { account, done });
                void send(account, Kind.image, joinBytes(key.id, Uint8Array.of(hops - 1))).catch(() => done());
            });
            if (!bytes || bytes.length !== image.size || mediaType(bytes) !== image.mime) continue;
            const desc = await describe(bytes, image.mime);
            if (!same(desc.cid, image.cid) || !(await permitted(account, link))) continue;
            requireOpen();
            if (!allowed(post)) break;
            await api.call("room_image_put", { ...key, bytes });
            return bytes;
        }
        throw fail("No connected member has this image. Try again when more people are online.");
    }
    async function shareImage(account: string, peer: Link, body: Uint8Array) {
        if (!(await permitted(account, peer))) return;
        const id = body.slice(0, 16),
            hops = body[16]!;
        const p = await get(id);
        if (p?.image && hops < 16 && view.images) {
            const bytes = await readImage(p, hops, account).catch(() => undefined);
            if (bytes && allowed(p) && (await get(id)) && peers.get(account) === peer) return send(account, Kind.block, joinBytes(id, bytes));
        }
        if (peers.get(account) === peer) return send(account, Kind.missing, id);
    }
    async function process(account: string, peer: Link, kind: number, body: Uint8Array) {
        if (!usable() || peers.get(account) !== peer) return;
        if (kind === Kind.goodbye) {
            disconnect(account);
            // A departure can also mean we were removed. Only the registry decides.
            await update(account);
            return;
        }
        if (kind === Kind.changed) {
            // A hint is never authority. Coalesce bursts and propagate only confirmed changes.
            if (peer.checkAt !== undefined && peer.checkAt > time()) await new Promise((resolve) => setTimeout(resolve, peer.checkAt! - time()));
            if (peers.get(account) !== peer || !usable()) return;
            peer.checkAt = time() + 250;
            await update(account);
            return;
        }
        if (kind === Kind.tips) {
            repairs = repairs.then(() => repair(account, peer, body)).catch(() => {});
            return;
        }
        if (kind === Kind.have) {
            mesh.have(account, body, time());
            retry();
            return;
        }
        if (kind === Kind.want) {
            mesh.want(account, body, time());
            return;
        }
        const id = body.subarray(0, 16);
        if (kind === Kind.reference) {
            if ((peer.referenceAt ?? 0) > time()) return;
            peer.referenceAt = time() + 150;
            if (!(await permitted(account, peer))) return;
            const parent = await get(id);
            if (peers.get(account) !== peer) return;
            if (parent && allowed(parent)) return send(account, Kind.original, joinBytes(id, parent.bytes));
            return send(account, Kind.unavailable, id);
        }
        if (kind === Kind.data) {
            if (!mesh.requested(account, id)) return;
            const post = await accept(account, body.subarray(16), (p) => p.id === toHex(id) && mesh.requested(account, id)).catch(
                () => undefined,
            );
            if (!post) {
                if (mesh.requested(account, id)) mesh.reject(account, id, time());
            } else {
                mesh.publish(id, time(), account);
                await count();
                emit();
            }
            retry();
            return;
        }
        if (kind === Kind.range) return offerRange(account, peer, body);
        if (kind === Kind.index) return index(account, body);
        if (kind === Kind.request) return offerBatch(account, peer, body);
        if (kind === Kind.batch) return batch(account, body);
        if (kind === Kind.image) {
            if (admitted >= 4) return;
            ++admitted;
            void shareImage(account, peer, body)
                .catch(() => {})
                .finally(() => --admitted);
        }
    }
    // On a renewed link, compare verified tips before pulling any bodies.
    // Reuse normal paged requests. Never let a fabricated tip drive unbounded
    // recursion, compete with manual scrollback or turn a first visit into a sync.
    const previousLinks = new Set<string>();
    let repairs = Promise.resolve();
    async function repair(account: string, peer: Link, ids: Uint8Array) {
        if (peer.tipsSeen || !usable() || peers.get(account) !== peer) return;
        if (!change) {
            // Restore only the newest page on a hidden reconnect. This is
            // history, so it cannot ring or move the live work estimator.
            if (job) return;
            peer.tipsSeen = true;
            await pull(account, cursor(), {});
            return;
        }
        if (!storage.size || view.detached) return;
        peer.tipsSeen = true;
        let missing = ids.length === 0;
        for (let i = 0; i < ids.length; i += 16) if (!storage.has(toHex(ids.subarray(i, i + 16)))) missing = true;
        if (!missing) return;
        const generation = cursorGeneration;
        let boundary = cursor();
        for (let i = 0; i < Math.floor(512 / PAGE); i++) {
            if (!usable() || generation !== cursorGeneration || job || !change || peers.get(account) !== peer) return;
            const resume: Repair = {};
            await pull(account, boundary, resume);
            if (!usable() || generation !== cursorGeneration) return;
            await count();
            emit();
            if (!resume.more || !resume.last) break;
            boundary = cursor(resume.last);
        }
    }
    let initial: Promise<void> = Promise.resolve();
    async function introduce(account: string, instance: string, kind: number) {
        if (!usable() || muted.has(account) || pending.has(account) || account === user) return;
        const prior = peers.get(account);
        if (prior?.instance === instance) {
            if (kind === Kind.hello) await send(account, Kind.welcome);
            return;
        }
        if (prior) disconnect(account, prior.instance);
        if (peers.size + pending.size >= GOSSIP_PEERS) return;
        pending.add(account);
        try {
            if (!(await eligible(account)) || !usable() || muted.has(account) || peers.size >= GOSSIP_PEERS) return;
            const peer: Link = { instance, queued: 0, work: Promise.resolve(), offered: new Set() };
            peers.set(account, peer);
            const returning = previousLinks.delete(account);
            previousLinks.add(account);
            if (previousLinks.size > 32) previousLinks.delete(previousLinks.values().next().value!);
            directory.connected(room, account);
            if (kind === Kind.hello) await send(account, Kind.welcome);
            linkChange();
            await initial;
            const retained = storage.size > 0;
            if (retained && usable()) {
                const tips = (await api.call("room_tips", { room })).filter((id) => storage.has(id)).slice(0, PAGE);
                const ids = new Uint8Array(tips.length * 16);
                tips.forEach((id, i) => ids.set(fromHex(id), 16 * i));
                if (ids.length) await send(account, Kind.tips, ids);
            }
            if (!change && usable()) {
                repairs = repairs.then(() => repair(account, peer, none)).catch(() => {});
            } else if (returning && retained && change && usable()) {
                hasRange = true;
                // A greeting may race the membership check on the receiving
                // side. Reconcile a known route even if its tip packet was lost.
                repairs = repairs.then(() => repair(account, peer, none)).catch(() => {});
            } else if (change && !hasRange && usable() && peers.size) {
                hasRange = true;
                await page(cursor());
            }
        } catch (e) {
            disconnect(account, instance);
            throw e;
        } finally {
            pending.delete(account);
        }
    }
    function receive(e: PeerEvent) {
        if (!usable() || e.kind !== "data") return;
        const packet = decodeFrame(e.data);
        if (packet && packet.room !== room) return;
        const value = packet ?? decodeHint(e.data, tag);
        if (!value) return;
        const { kind, body } = value;
        if (kind === Kind.hello || kind === Kind.welcome) {
            void introduce(e.from, e.instance, kind).catch(() => {});
            return;
        }
        const peer = peers.get(e.from);
        if (!peer || peer.instance !== e.instance) return;
        if (kind === Kind.original || kind === Kind.unavailable) {
            if (lookup?.account === e.from && lookup.id === toHex(body.subarray(0, 16)))
                lookup.done(kind === Kind.original ? body.subarray(16) : undefined);
            return;
        }
        if (kind === Kind.block || kind === Kind.missing) {
            const request = blocks.get(toHex(body.subarray(0, 16)));
            if (request?.account === e.from) request.done(kind === Kind.block ? body.subarray(16) : undefined);
            return;
        }
        if (peer.queued >= 48) return;
        ++peer.queued;
        peer.work = peer.work
            .then(() => process(e.from, peer, kind, body))
            .catch(() => {})
            .finally(() => --peer.queued);
    }
    let seeking = false;
    async function seek() {
        if (!usable() || seeking || peers.size >= MAX_DIALS) return;
        seeking = true;
        const attempted = new Set([user, ...peers.keys()]);
        try {
            // Try live routes only after confirming common membership.
            for (let sample = -1; sample < 4 && usable() && peers.size < MAX_DIALS; sample++) {
                const list = sample < 0 ? await directory.candidates(room) : await api.call("room_peers", { name: room, limit: 32 });
                const next = list.filter((a) => !attempted.has(a) && !muted.has(a));
                if (!next.length && sample >= 0 && list.length < 32) break;
                const dial = async () => {
                    while (usable() && peers.size < MAX_DIALS && next.length) {
                        const a = next.shift()!;
                        if (attempted.has(a) || dialing.has(a)) continue;
                        attempted.add(a);
                        dialing.add(a);
                        try {
                            await port.send(a, encodeFrame(Kind.hello, room, none), undefined, "data");
                        } catch {
                            /* unreachable */
                        } finally {
                            dialing.delete(a);
                        }
                    }
                };
                await Promise.all([dial(), dial()]);
                if (sample >= 0 && list.length < 32) break;
            }
        } finally {
            seeking = false;
        }
    }
    let revision = "",
        bans = 0;
    async function loadPolicy() {
        const [row, hidden] = await Promise.all([api.call("room", { name: room }), api.call("room_mutes", {})]);
        if (stopped) return;
        if (!row || !row.joined || row.banned) {
            ready = false;
            view.kept = false;
            unbind?.();
            unbind = undefined;
            clearTimeout(alarm);
            peers.clear();
            storage.clear();
            sources.clear();
            job?.done();
            for (const request of blocks.values()) request.done();
            view.loading = false;
            view.error = "Join the room to read or post messages.";
            emit();
            revoked();
            throw fail(view.error);
        }
        work.policy(row);
        const next = [row.images, row.slow, row.bans, row.work_target, row.work_since, row.work_revision].join("/");
        const changed = !!revision && revision !== next;
        if (row.bans < bans || (!view.images && row.images) || [...muted].some((a) => !hidden.includes(a))) mesh.restore();
        const purge = !!revision && row.bans !== bans;
        revision = next;
        bans = row.bans;
        muted.clear();
        for (const name of hidden) muted.add(name);
        view.images = row.images;
        view.slow = row.slow;
        for (const [id, p] of storage)
            if (!allowed(p)) {
                storage.delete(id);
                sources.delete(id);
                mesh.suppress(fromHex(id));
                blocks.get(id)?.done();
            }
        return { changed, purge };
    }
    async function update(from?: string) {
        await initial;
        if (stopped) return;
        const result = await loadPolicy();
        if (!result?.changed || !usable()) return;
        await Promise.allSettled([...peers.keys()].filter((a) => a !== from).map((a) => send(a, Kind.changed)));
        if (!usable()) return;
        if (result.purge) {
            storage.clear();
            sources.clear();
            cutoff = undefined;
            view.detached = false;
            emit();
            if (change) await page(cursor(), false);
        }
        emit();
    }
    async function refresh() {
        if (stopped) return;
        await loadPolicy();
        if (!usable()) return;
        for (const account of peers.keys()) if (!(await eligible(account))) disconnect(account);
        storage.clear();
        sources.clear();
        cutoff = undefined;
        view.detached = false;
        if (change) await page(cursor());
        void seek().catch(problem);
    }
    async function begin() {
        try {
            const digest = await sha(new TextEncoder().encode(room));
            tag = digest.slice(0, 8);
            await loadPolicy();
            if (stopped) return;
            await port.present();
            if (stopped) return;
            unbind = directory.bind(room, tag);
            ready = true;
            if (change) await page(cursor(), false);
            void seek().catch(problem);
        } catch (e) {
            view.loading = false;
            problem(e);
        }
    }
    initial = begin();
    return {
        room,
        awake(value: boolean) {
            if (stopped || value === awake) return;
            if (!value) {
                work.pause();
                for (const account of peers.keys()) void send(account, Kind.goodbye).catch(() => {});
                awake = false;
                ++cursorGeneration;
                for (const account of peers.keys()) disconnect(account);
                mesh.setPeers([], time());
                job?.done();
                clearTimeout(alarm);
            } else {
                awake = true;
                void initial
                    .then(async () => {
                        if (!usable()) return;
                        await loadPolicy();
                        if (usable()) await seek();
                    })
                    .catch(problem);
            }
        },
        loaded: () => initial,
        atHead: () => ready && !!change && !view.detached && !view.error,
        kept: () => !!view.kept,
        work,
        rejected(id: string) {
            storage.delete(id);
            sources.delete(id);
            mesh.suppress(fromHex(id));
            blocks.get(id)?.done();
            emit();
        },
        keep(enabled: boolean) {
            view.kept = enabled;
            emit();
        },
        hide() {
            change = undefined;
            work.pause();
            lookup?.done();
            ++cursorGeneration;
            job?.done();
            storage.clear();
            view.posts = [];
            cutoff = undefined;
            view.detached = false;
            view.loading = false;
        },
        show(listener: (v: RoomView) => void) {
            change = listener;
            view.loading = true;
            emit();
            void initial
                .then(() => {
                    if (change === listener && usable()) return refresh();
                })
                .catch(problem);
        },
        receive,
        refresh,
        lost(account: string, instance: string) {
            if (peers.get(account)?.instance !== instance) return;
            disconnect(account, instance);
            void seek().catch(problem);
        },
        update,
        async mute(account: string, muting: boolean) {
            if (muting) {
                muted.add(account);
                forget(account);
                if (peers.has(account)) {
                    void send(account, Kind.goodbye).catch(() => {});
                    disconnect(account);
                }
            } else {
                muted.delete(account);
                mesh.restore();
                await refresh();
            }
        },
        async ban(account: string, banned: boolean) {
            await update();
            if (banned) {
                disconnect(account);
                forget(account);
            } else {
                mesh.restore();
                await refresh();
            }
        },
        async latest() {
            await initial;
            requireOpen();
            view.detached = false;
            storage.clear();
            sources.clear();
            cutoff = undefined;
            await page(cursor());
        },
        async older() {
            await initial;
            requireOpen();
            if (view.loading || !view.more || !cutoff) return;
            await page(cursor(cutoff));
        },
        async react(post: RoomPost, emoji: string, on: boolean) {
            await initial;
            requireOpen();
            const code = REACTIONS.indexOf(emoji) + 1;
            const parent = storage.get(post.id);
            if (!code || !parent || parent.reaction || !allowed(parent) || !same(parent.bytes, post.bytes))
                throw fail("Choose a visible message and reaction.");
            const mine = view.posts.find((p) => p.id === parent.id)?.reactions?.some((r) => r.emoji === emoji && r.by.includes(user)) ?? false;
            if (on === mine) return;
            const p = await work.spend((receipt) =>
                api.call("room_react", { room, reply_to: parent.id, reaction: on ? code : code | 128, receipt: receipt ?? none }),
            );
            if (!usable()) return;
            keep(p);
            mesh.publish(fromHex(p.id), time());
            await count();
            emit();
        },
        async post(text: string, image?: File, replyTo?: RoomPost) {
            await initial;
            requireOpen();
            if (!text.trim() && !image) throw fail("Write a message or choose an image.");
            if (image && !view.images) throw fail("Images are disabled in this room.");
            if (image && image.size > IMAGE_LIMIT) throw fail("Images must be 256 KiB or smaller.");
            const bytes = image ? new Uint8Array(await image.arrayBuffer()) : none;
            const picture = image ? await describe(bytes, image.type) : null;
            requireOpen();
            // The signed envelope contains only the original 128-bit post ID.
            // Resolve the actual retained post inside this room before signing.
            if (replyTo) {
                if (replyTo.room !== room || !allowed(replyTo)) throw fail("Choose a message in this room.");
                const parent = await get(fromHex(replyTo.id));
                if (!parent || parent.author !== replyTo.author || !same(parent.bytes, replyTo.bytes))
                    throw fail("That message is no longer available.");
                requireOpen();
            }
            const args = { room, text: new TextEncoder().encode(text), reply_to: replyTo?.id ?? null, image: picture };
            const p = await work.spend((receipt) =>
                receipt ? api.call("room_post_reserved", { ...args, receipt }) : api.call("room_post", args),
            );
            const id = fromHex(p.id);
            if (image) await api.call("room_image_put", { room, id, bytes });
            if (!usable()) return;
            keep(p);
            mesh.publish(id, time());
            await count();
            emit();
        },
        fetchReply,
        async image(post: RoomPost) {
            requireOpen();
            const p = await get(fromHex(post.id));
            if (!p?.image || !allowed(p)) throw fail("Image no longer available.");
            const bytes = await readImage(p);
            requireOpen();
            if (!allowed(p)) throw fail("Image unavailable.");
            return new Blob([bytes.slice()], { type: p.image.mime });
        },
        close() {
            if (stopped) return;
            for (const account of peers.keys()) void send(account, Kind.goodbye).catch(() => {});
            stopped = true;
            work.close();
            unbind?.();
            unbind = undefined;
            change = undefined;
            lookup?.done();
            peers.clear();
            storage.clear();
            sources.clear();
            job?.done();
            for (const request of blocks.values()) request.done();
            clearTimeout(alarm);
        },
    };
}

export function roomController(api: Plugin, port: LivePeer, miner?: () => RoomMiner) {
    const directory = discovery(api);
    type Session = ReturnType<typeof stream>;
    const live = new Map<string, Session>();
    let current: { session: Session } | undefined;
    let user = "";
    // Resolve the group once, before admitting notifications. Never wait on a digest between an alert and its clear.
    const follows = new Map<string, Uint8Array>();
    const badges = new Map<string, number>();
    const listeners = new Set<() => void>();
    let epoch = 0,
        version = 0,
        badgeRead = 0,
        restoreRead = 0;
    const notify = () => {
        ++version;
        for (const f of listeners) f();
    };
    const visible = () => port.visibility?.visible() ?? true;
    const reading = (room: string) => current?.session.room === room && visible() && current.session.atHead();
    async function loadBadges() {
        const request = ++badgeRead;
        const result = await api.call("room_badges", {});
        if (request !== badgeRead || !user) return;
        badges.clear();
        for (const { room, count } of result) badges.set(room, count);
        notify();
    }
    function clear(group: Uint8Array, account?: string) {
        void port.clearMention(group, account).catch(() => {});
    }
    async function seen(room: string) {
        if (!reading(room)) return;
        const start = epoch;
        // Dismiss now. A slower badge write must never clear a later mention after the reader leaves.
        const group = follows.get(room);
        if (group) clear(group);
        await api.call("room_seen", { room });
        if (start === epoch) await loadBadges();
    }
    function unfollow(room: string) {
        const group = follows.get(room);
        if (!group) return;
        follows.delete(room);
        clear(group);
        const session = live.get(room);
        if (session && session !== current?.session && !session.kept()) remove(session);
        else session?.awake(visible());
        notify();
    }
    function ensure(room: string, group: Uint8Array) {
        follows.set(room, group);
        live.get(room)?.awake(true);
        if (!live.has(room)) {
            const session: Session = stream(
                room,
                user,
                api,
                port,
                directory,
                () => {},
                () => {
                    remove(session);
                    unfollow(room);
                },
                miner,
            );
            live.set(room, session);
            session.hide();
        }
    }
    async function restore(access: { status: string; retained: boolean }, request: number) {
        if (!user || request !== restoreRead) return;
        if (access.status !== "allowed" || !access.retained) {
            for (const room of follows.keys()) unfollow(room);
            return;
        }
        const rooms = await api.call("room_follows", {});
        if (request !== restoreRead || !user) return;
        for (const room of follows.keys()) if (!rooms.includes(room)) unfollow(room);
        const groups = await Promise.all(
            rooms.map(async (room) => follows.get(room) ?? (await sha(new TextEncoder().encode("chat/room/mention/v1\0" + room))).slice(0, 16)),
        );
        if (request !== restoreRead || !user) return;
        rooms.forEach((room, i) => ensure(room, groups[i]));
        notify();
    }
    async function follow(room: string, enabled: boolean) {
        const start = epoch;
        if (!user) throw fail("Sign in to follow rooms.");
        if (!enabled && !follows.has(room)) return;
        if (enabled) {
            const access = await port.retention(
                "request",
                "Keep selected rooms in sync and receive alerts when someone mentions you while Home is open. No microphone or camera access.",
            );
            if (access.status !== "allowed" || !access.retained)
                throw fail("Allow background access in Home’s Chat settings, then try Follow again.");
        }
        if (start !== epoch) return;
        ++restoreRead;
        try {
            await api.call("room_follow", { room, enabled });
        } catch (e) {
            if (enabled && start === epoch && !follows.size) await port.retention("release").catch(() => {});
            throw e;
        }
        if (start !== epoch) return;
        if (enabled) {
            const access = await port.retention("status");
            if (start !== epoch) return;
            await restore(access, ++restoreRead);
            if (!follows.has(room)) throw fail("Background access is no longer available.");
        } else {
            unfollow(room);
            if (!follows.size) await port.retention("release");
        }
    }
    function active() {
        if (!current) throw fail("Open a room first.");
        return current.session;
    }
    function remove(session: Session) {
        if (live.get(session.room) !== session) return;
        if (current?.session === session) current = undefined;
        live.delete(session.room);
        session.close();
    }
    function hide() {
        if (!current) return;
        const { session } = current;
        current = undefined;
        if (session.kept() || follows.has(session.room)) session.hide();
        else remove(session);
    }
    function stop() {
        for (const s of live.values()) remove(s);
    }
    const rooms: RoomController = {
        revision: () => version,
        subscribe(f) {
            listeners.add(f);
            return () => {
                listeners.delete(f);
            };
        },
        unread: (name) => badges.get(name) ?? 0,
        following: (name) => follows.has(name),
        follow,
        list: (prefix, mine, after) => api.call("rooms", { prefix, mine, first: 24, after: after ?? null }),
        info: (name) => api.call("room", { name }),
        async create(name, title, description) {
            await api.call("room_create", { name, title, description, accent: 210 });
        },
        async join(name) {
            await api.call("room_join", { name });
        },
        async leave(name) {
            const session = live.get(name);
            if (session) remove(session);
            const start = epoch;
            await api.call("room_leave", { name });
            if (start !== epoch) return;
            const retained = follows.has(name);
            unfollow(name);
            badges.delete(name);
            notify();
            if (retained && !follows.size) await port.retention("release").catch(() => {});
        },
        async ban(name, account, banned) {
            const start = epoch;
            await api.call("room_ban", { name, account, banned });
            if (start !== epoch) return;
            const group = follows.get(name);
            if (banned && group) clear(group, account);
            await live.get(name)?.ban(account, banned);
        },
        async mute(account, muted) {
            const start = epoch;
            await api.call("room_mute", { account, muted });
            if (start !== epoch) return;
            if (muted) for (const group of follows.values()) clear(group, account);
            await loadBadges();
            await Promise.all([...live.values()].map((s) => s.mute(account, muted)));
        },
        prepare: (on) => active().work.enable(on),
        report: (on) => active().work.report(on),
        async workPolicy(name, target) {
            await api.call("room_set_work", { name, target });
            await live.get(name)?.update();
        },
        async policy(name, images, slow) {
            await api.call("room_policy", { name, images, slow });
            await live.get(name)?.update();
        },
        keep(name, enabled) {
            const session = live.get(name);
            if (!session) return;
            session.keep(enabled);
            if (!enabled && current?.session !== session && !follows.has(name)) remove(session);
        },
        kept: (name) => live.get(name)?.kept() ?? false,
        open(name, change) {
            hide();
            const prior = live.get(name);
            const session: Session =
                prior ??
                stream(
                    name,
                    user,
                    api,
                    port,
                    directory,
                    change,
                    () => {
                        remove(session);
                        unfollow(name);
                    },
                    miner,
                );
            live.set(name, session);
            const opening = (current = { session });
            session.awake(visible() || follows.has(name));
            if (prior) session.show(change);
            session
                .loaded()
                .then(() => {
                    if (current === opening && badges.has(name)) void seen(name).catch(() => {});
                })
                .catch(() => {});
            return () => {
                if (current === opening) hide();
            };
        },
        refresh: () => active().refresh(),
        async latest() {
            const session = active();
            await session.latest();
            if (current?.session === session && badges.has(session.room)) await seen(session.room);
        },
        older: () => active().older(),
        react: (post, emoji, on) => active().react(post, emoji, on),
        post: (text, image, replyTo) => active().post(text, image, replyTo),
        fetchReply: (post) => active().fetchReply(post),
        image: (post) => active().image(post),
    };
    return {
        rooms,
        start(owner: string, openRoom?: (name: string) => void) {
            user = owner;
            const start = ++epoch;
            const request = ++restoreRead;
            void port
                .retention("status")
                .then((a) => restore(a, request))
                .catch(() => {});
            const grant = port.onRetention((a) => {
                void restore(a, ++restoreRead).catch(() => {});
            });
            const visibility = port.visibility?.onVisibility((shown) => {
                for (const session of live.values()) session.awake(shown || follows.has(session.room));
                if (!shown) current?.session.work.pause();
                else if (current) void seen(current.session.room).catch(() => {});
            });
            void loadBadges()
                .then(() => {
                    if (start === epoch && current && badges.has(current.session.room)) void seen(current.session.room).catch(() => {});
                })
                .catch(() => {});
            const opened = port.onMentionOpen((group) => {
                if (start !== epoch || !openRoom) return;
                for (const [room, digest] of follows) {
                    if (!same(group, digest) || !live.has(room)) continue;
                    if (current?.session.room === room) void rooms.latest().catch(() => {});
                    openRoom(room);
                    return;
                }
            });
            const mention = api.on("room_mention", ({ room, author }) => {
                if (start !== epoch || !live.has(room)) return;
                if (reading(room)) void seen(room).catch(() => {});
                else {
                    void loadBadges().catch(() => {});
                    const group = follows.get(room);
                    if (group) void port.mention(author, group).catch(() => {});
                }
            });
            const rejected = api.on("room_rejected", ({ room, id }) => live.get(room)?.rejected(id));
            const off = api.on("room_changed", ({ name }) => {
                void live
                    .get(name)
                    ?.update()
                    .catch(() => {});
            });
            return () => {
                off();
                ++epoch;
                ++restoreRead;
                ++badgeRead;
                visibility?.();
                grant();
                opened();
                mention();
                follows.clear();
                badges.clear();
                rejected();
                stop();
                notify();
                user = "";
            };
        },
        close(account: string, instance: string) {
            for (const s of live.values()) s.lost(account, instance);
        },
        receive(e: PeerEvent) {
            if (e.kind !== "data") return;
            const room = directory.route(e.data);
            if (room) live.get(room)?.receive(e);
        },
    };
}
