import { type ChatPlugin, type Room, type RoomPost, type RoomWork, toHex } from "../plugin";
import { createRoomMiner, type RoomMiner, type WorkQuote } from "./work";

export const LIFETIME = 600;
const LOCAL = 0x80000000;
const data = (b: Uint8Array) => new DataView(b.buffer, b.byteOffset, b.length);
const utf8 = new TextEncoder();
const bad = () => Error("Invalid room reservation.");
const hash = async (...parts: Uint8Array[]) => {
    const bytes = new Uint8Array(parts.reduce((n, p) => n + p.length, 0));
    let at = 0;
    for (const part of parts) {
        bytes.set(part, at);
        at += part.length;
    }
    return new Uint8Array(await crypto.subtle.digest("SHA-256", bytes));
};

// Fixed PSSZ { revision, window, issued, effort, previous[16], nonce }.
// Keep the source bit so a subsequently opened round cannot change the ticket.
export function receiptFor(w: RoomWork, previous: Uint8Array) {
    if (previous.length !== 16) throw bad();
    const b = new Uint8Array(41),
        v = data(b);
    b[0] = 40;
    v.setUint32(1, w.revision, true);
    v.setUint32(5, w.window + (w.native ? 0 : LOCAL), true);
    v.setUint32(9, w.now, true);
    v.setUint32(13, w.effort, true);
    b.set(previous, 17);
    return b;
}
export async function workQuote(room: string, w: RoomWork, b: Uint8Array, spent?: number): Promise<WorkQuote> {
    if (b.length !== 41 || b[0] !== 40 || w.chain.length !== 32 || !w.target) throw bad();
    const v = data(b),
        issued = v.getUint32(9, true),
        end = issued + LIFETIME;
    if (
        v.getUint32(1, true) !== w.revision ||
        v.getUint32(13, true) !== w.effort ||
        v.getUint32(5, true) !== w.window + (w.native ? 0 : LOCAL) ||
        Math.floor(issued / 420) !== w.window ||
        issued < w.start ||
        (w.end && issued >= w.end) ||
        issued > w.now ||
        (spent !== undefined && (spent < issued || spent >= end || spent > w.now))
    )
        throw bad();
    const owner = BigInt(w.owner),
        context = new Uint8Array(12);
    data(context).setUint32(0, w.since, true);
    data(context).setBigUint64(4, owner, true);
    const scope = await hash(utf8.encode("chat/room/v1\0"), w.chain, context, b.subarray(17, 33), utf8.encode(room));
    const challenge = await hash(utf8.encode("chat/reserve/v1\0"), scope, b.subarray(0, 33));
    return {
        scope,
        challenge,
        owner,
        seed: w.seed,
        program: w.program,
        difficulty: w.difficulty,
        window: w.window,
        effort: w.effort,
        expires: end * 1000,
    };
}

// Count each observed spend slot once even across duplicate deliveries or
// competing signatures. Skip partial buckets after a gap or a cold start.
export function observations(start: number) {
    let first = Math.floor(start / 30) + 1;
    const buckets = new Map<number, Set<string>>();
    const remembered = new Set<string>();
    return {
        record(now: number, key: string) {
            const bucket = Math.floor(now / 30);
            if (bucket < first || remembered.has(key)) return;
            if (bucket > first + 1) {
                buckets.clear();
                remembered.clear();
                first = bucket + 1;
                return;
            }
            const set = buckets.get(bucket) ?? new Set<string>();
            set.add(key);
            remembered.add(key);
            buckets.set(bucket, set);
        },
        closed(now: number) {
            const current = Math.floor(now / 30),
                bucket = current - 1;
            if (bucket < first) return;
            const complete = bucket === first;
            first = complete ? current : current + 1;
            const posts = buckets.get(bucket)?.size ?? 0;
            for (const [b, seen] of buckets)
                if (b < current - LIFETIME / 30) {
                    for (const key of seen) remembered.delete(key);
                    buckets.delete(b);
                }
            if (complete) return { bucket, posts };
        },
    };
}

type Slot = { controller: AbortController; deadline?: ReturnType<typeof setTimeout>; receipt?: Uint8Array; sending?: boolean };
export type WorkStatus = {
    target: number;
    state: "off" | "preparing" | "ready" | "sending" | "expired";
    effort?: number;
    reporting: boolean;
};
export function reservations(
    api: Pick<ChatPlugin, "call">,
    name: string,
    account: string,
    changed: (state: WorkStatus) => void,
    problem: (e: unknown) => void,
    factory: () => RoomMiner = createRoomMiner,
) {
    let miner: RoomMiner | undefined, slot: Slot | undefined, policy: Room | undefined;
    let status: WorkStatus = { target: 0, state: "off", reporting: false };
    const notify = (delta: Partial<WorkStatus>) => changed((status = { ...status, ...delta }));
    // Use a typed byte argument so Supervisor also returns the seed, program,
    // chain and previous ID through its Uint8Array transport.
    const encoded = utf8.encode(name);
    const quote = (author = account, revision = 0, window = 0) => api.call("room_work", { name:encoded, revision, account: author, window });
    const engine = () => (miner ??= factory());
    let closed = false;
    let reporting: AbortController | undefined, timer: ReturnType<typeof setTimeout> | undefined;
    let counts: ReturnType<typeof observations> | undefined;
    function observe(p: RoomPost, now: number) {
        if (p.receipt.length) counts?.record(now, p.author + "/" + toHex(p.receipt.subarray(17, 33)));
    }
    function report(on: boolean) {
        reporting?.abort();
        clearTimeout(timer);
        counts = undefined;
        reporting = undefined;
        if (!on || closed || !policy?.work_target || !policy.admins.includes(account)) {
            if (status.reporting) notify({ reporting: false });
            return;
        }
        const task = (reporting = new AbortController());
        notify({ reporting: true });
        async function sample() {
            try {
                const w = await quote();
                if (task.signal.aborted) return;
                counts ??= observations(w.now);
                const bucket = counts.closed(w.now);
                if (bucket) await api.call("room_report_work", { name, ...bucket });
                if (!task.signal.aborted) timer = setTimeout(sample, (31 - (w.now % 30)) * 1000);
            } catch (e) {
                if (!task.signal.aborted) {
                    report(false);
                    problem(e);
                }
            }
        }
        void sample();
    }
    function cancel(state: "off" | "expired" = "off") {
        clearTimeout(slot?.deadline);
        slot?.controller.abort();
        slot = undefined;
        notify({ state });
    }
    async function prepare() {
        if (closed || !status.target || slot) return;
        const next: Slot = { controller: new AbortController() };
        slot = next;
        notify({ state: "preparing" });
        try {
            const start = performance.now();
            const [w, previous] = await Promise.all([quote(), api.call("room_work_head", { room: encoded })]);
            if (slot !== next) return;
            const b = receiptFor(w, previous),
                q = await workQuote(name, w, b);
            if (slot !== next) return;
            next.deadline = setTimeout(
                () => {
                    if (slot === next) cancel("expired");
                },
                Math.max(0, LIFETIME * 1000 - (performance.now() - start)),
            );
            const result = await engine().mine(q, next.controller.signal);
            if (slot !== next) return;
            data(b).setBigUint64(33, result.nonce, true);
            next.receipt = b;
            notify({ state: "ready", effort: w.effort });
        } catch (e) {
            if (slot === next) {
                cancel();
                problem(e);
            }
        }
    }
    function pause() {
        report(false);
        cancel();
    }
    return {
        policy(row: Room) {
            if (policy?.work_since !== row.work_since || policy?.work_target !== row.work_target) {
                if (slot || reporting) pause();
                notify({ target: row.work_target, effort: undefined });
            }
            policy = row;
            if (reporting && !row.admins.includes(account)) report(false);
        },
        enable(on: boolean) {
            if (on) void prepare();
            else cancel();
        },
        report,
        disconnected() {
            report(false);
        },
        async spend(send: (receipt?: Uint8Array) => Promise<RoomPost>) {
            if (!status.target) return send();
            const ready = slot;
            if (!ready?.receipt || ready.sending) throw Error("Prepare a reservation before sending.");
            ready.sending = true;
            notify({ state: "sending" });
            try {
                const post = await send(ready.receipt);
                observe(post, post.spent_at);
                if (slot === ready) {
                    cancel();
                    void prepare();
                }
                return post;
            } catch (e) {
                if (slot === ready) cancel();
                throw e;
            }
        },
        async verify(p: RoomPost, live: boolean) {
            if (!p.receipt.length) {
                if (status.target) throw bad();
                return;
            }
            const b = p.receipt;
            if (b.length !== 41 || closed) throw bad();
            const v = data(b),
                w = await quote(p.author, v.getUint32(1, true), v.getUint32(5, true));
            if (policy && w.since !== policy.work_since) throw bad();
            const q = await workQuote(name, w, b, p.spent_at);
            // A previously spent post remains readable on historical pulls.
            if (closed || (live && w.now * 1000 >= q.expires) || !(await engine().verify(q, v.getBigUint64(33, true)))) throw bad();
            return w.now;
        },
        observe,
        pause,
        close() {
            closed = true;
            pause();
            miner?.close();
        },
    };
}
