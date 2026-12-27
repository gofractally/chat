import { suite } from "../spec";
import type { ChatPlugin, Methods, Room, RoomPost, RoomWork } from "../../ui/src/plugin";
import { observations, receiptFor, reservations, workQuote, type WorkStatus } from "../../ui/src/rooms/reservations";
import type { RoomMiner, WorkQuote } from "../../ui/src/rooms/work";

const { it, expect, afterEach } = suite("lib/reservations");
const room: Room = {
    name: "room", title: "Room", description: "", picture: "", accent: 0,
    creator: "alice", admins: ["alice"], created: 100, members: 3, bans: 0,
    joined: true, banned: false, images: true, slow: 0,
    work_target: 1, work_since: 5, work_revision: 9,
};
const policy: RoomWork = {
    target: 1, effort: 256, revision: 9, since: 5, start: 4100, end: 0,
    now: 4205, owner: "655149500968468480", chain: new Uint8Array(32).fill(7),
    window: 10, difficulty: 18, seed: new Uint8Array(32).fill(2),
    native: false, program: new Uint8Array(),
};
const previous = new Uint8Array(16).fill(3);
const nonce = 0x0102030405060708n;
function signedReceipt() {
    const receipt = receiptFor(policy, previous);
    new DataView(receipt.buffer).setBigUint64(33, nonce, true);
    return receipt;
}
function post(receipt = signedReceipt(), spent_at = policy.now): RoomPost {
    return {
        room: room.name, id: "01".repeat(16), author: "alice", text: "Hello",
        at_ms: spent_at * 1000, observed_ms: spent_at * 1000, tick: 0, parents: [],
        mentioned: false, pending: false, reaction: 0, reply_to: null, image: null, bytes: new Uint8Array(), receipt, spent_at,
    };
}

it("counts a five-minute burst and nine quiet intervals exactly once", () => {
    const monitor = observations(7);
    monitor.record(29, "partial");
    expect(monitor.closed(30)).toBeUndefined();
    for (let i = 0; i < 300; i++) {
        monitor.record(31, "slot" + i);
        monitor.record(59, "slot" + i);
    }
    let total = 0;
    for (let bucket = 1; bucket <= 10; bucket++) {
        const now = (bucket + 1) * 30;
        const closed = monitor.closed(now);
        expect(closed).toEqual({bucket, posts: bucket === 1 ? 300 : 0});
        expect(monitor.closed(now + 1)).toBeUndefined();
        total += closed!.posts;
    }
    expect(total / 300).toBe(1);
});

it("keeps the next interval if a delivery beats the report and ignores late deliveries", () => {
    const monitor = observations(7);
    monitor.record(59, "older");
    monitor.record(60, "newer");
    expect(monitor.closed(61)).toEqual({bucket: 1, posts: 1});
    monitor.record(59, "late");
    monitor.record(89, "newer");
    expect(monitor.closed(91)).toEqual({bucket: 2, posts: 1});
});

it("counts a competing spend once even when replayed across reports for 599 seconds", () => {
    const monitor = observations(7);
    monitor.record(30, "alice/head");
    monitor.record(60, "alice/head");
    expect(monitor.closed(61)).toEqual({bucket: 1, posts: 1});
    for (let bucket = 2; bucket <= 20; bucket++) {
        monitor.record(bucket * 30 + 29, "alice/head");
        expect(monitor.closed((bucket + 1) * 30)).toEqual({bucket, posts: 0});
    }
    expect(monitor.closed(660)).toEqual({bucket: 21, posts: 0});
    monitor.record(661, "alice/another-head");
    expect(monitor.closed(690)).toEqual({bucket: 22, posts: 1});
});

it("skips an observation gap instead of reporting missing traffic as zero", () => {
    const monitor = observations(7);
    monitor.record(31, "before");
    monitor.record(127, "incomplete");
    expect(monitor.closed(131)).toBeUndefined();
    expect(monitor.closed(151)).toBeUndefined();
    monitor.record(162, "after");
    expect(monitor.closed(181)).toEqual({bucket: 5, posts: 1});
});

it("waits for a complete interval after an idle device misses reports", () => {
    const monitor = observations(7);
    expect(monitor.closed(131)).toBeUndefined();
    monitor.record(139, "partial");
    expect(monitor.closed(151)).toBeUndefined();
    monitor.record(162, "after");
    expect(monitor.closed(181)).toEqual({bucket: 5, posts: 1});
});

it("encodes one fixed PSSZ receipt and derives a stable application scope and challenge", async () => {
    const b = signedReceipt();
    expect(b).toEqual(Uint8Array.of(40, 9, 0, 0, 0, 10, 0, 0, 128, 109, 16, 0, 0, 0, 1, 0, 0,
        3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 3, 8, 7, 6, 5, 4, 3, 2, 1));
    const storage = new Uint8Array(80);
    storage.set(b, 7);
    const q = await workQuote(room.name, policy, storage.subarray(7, 48));
    expect(q.owner).toBe(655149500968468480n);
    expect(q.expires).toBe(4_805_000);
    expect(q.scope).toEqual(Uint8Array.of(108, 88, 187, 247, 225, 135, 65, 159, 239, 68, 50, 125, 64, 160, 31,
        191, 59, 230, 53, 195, 143, 217, 15, 158, 116, 35, 189, 200, 233, 41, 87, 113));
    expect(q.challenge).toEqual(Uint8Array.of(17, 159, 94, 8, 203, 177, 137, 4, 221, 110, 186, 238, 175, 70, 61,
        157, 208, 238, 215, 54, 146, 89, 99, 41, 151, 215, 49, 146, 143, 206, 213, 159));
    expect((await workQuote(room.name, policy, receiptFor(policy, previous))).challenge).toEqual(q.challenge);
});

it("changes the work for a different chain, room, author, generation, head or round source", async () => {
    const b = signedReceipt();
    const original = await workQuote(room.name, policy, b);
    const native = {...policy, native: true, program: new Uint8Array(32)};
    const others = await Promise.all([
        workQuote(room.name, {...policy, chain: new Uint8Array(32)}, b),
        workQuote("other", policy, b),
        workQuote(room.name, {...policy, owner: "655149500968468481"}, b),
        workQuote(room.name, {...policy, since: 6}, b),
        workQuote(room.name, policy, receiptFor(policy, new Uint8Array(16))),
        workQuote(room.name, native, receiptFor(native, previous)),
    ]);
    for (const q of others) expect(q.challenge).not.toEqual(original.challenge);
    await expect(workQuote(room.name, native, b)).rejects.toThrow("Invalid");
});

it("rejects malformed, stale or forged policy fields before invoking the miner", async () => {
    expect(() => receiptFor(policy, new Uint8Array(15))).toThrow("Invalid");
    const b = signedReceipt();
    await expect(workQuote(room.name, policy, b.slice(1))).rejects.toThrow("Invalid");
    for (const offset of [0, 1, 5, 8, 12, 13]) {
        const altered = b.slice();
        altered[offset] ^= 1;
        await expect(workQuote(room.name, policy, altered)).rejects.toThrow("Invalid");
    }
    for (const delta of [
        {revision: 10}, {target: 0}, {effort: 255}, {now: policy.now - 1},
        {start: policy.now + 1}, {end: policy.now}, {chain: new Uint8Array(31)},
    ]) await expect(workQuote(room.name, {...policy, ...delta}, b)).rejects.toThrow("Invalid");
    const wrong = {...policy, window: 11};
    await expect(workQuote(room.name, wrong, receiptFor(wrong, previous))).rejects.toThrow("Invalid");
});

function deferred<T>() {
    let resolve!: (value: T) => void;
    const promise = new Promise<T>(done => { resolve = done; });
    return {promise, resolve};
}

// Resolve even cancelled jobs on purpose. A worker result or quote may already
// be in the event queue when the user leaves, changes rooms or disables work.
const cleanup: (() => void)[] = [];
afterEach(() => { for (const close of cleanup.splice(0)) close(); });
function client(initial = room) {
    const state = {
        snapshot: {...policy}, head: previous, closed: false, opened: false,
        hold: undefined as Promise<void> | undefined,
    };
    const calls: Methods["room_work"]["args"][] = [];
    const events: WorkStatus[] = [];
    const errors: unknown[] = [];
    const jobs: {quote: WorkQuote; signal: AbortSignal; finish: () => void}[] = [];
    const checks: {quote: WorkQuote; nonce: bigint}[] = [];
    const api = {
        async call(method: string, args: Methods["room_work"]["args"]) {
            if (method === "room_work_head") return state.head;
            if (method !== "room_work") throw Error("Unexpected call " + method);
            calls.push(args);
            const snapshot = state.snapshot;
            if (state.hold) await state.hold;
            return snapshot;
        },
    } as unknown as Pick<ChatPlugin, "call">;

    const miner: RoomMiner = {
        async mine(quote, signal) {
            const work = deferred<void>();
            jobs.push({quote, signal, finish: () => work.resolve()});
            await work.promise;
            return {nonce, digest: new Uint8Array(32)};
        },
        async verify(quote, n) {
            checks.push({quote, nonce: n});
            return n === nonce;
        },
        close() { state.closed = true; },
    };
    const controller = reservations(api, room.name, "alice", s => events.push(s), e => errors.push(e), () => {
        state.opened = true;
        return miner;
    });
    controller.policy(initial);
    cleanup.push(controller.close);
    const status = () => events[events.length - 1];
    async function until(condition: () => boolean) {
        const stop = performance.now() + 2000;
        while (!condition()) {
            if (errors.length) throw errors[0];
            if (performance.now() > stop) throw Error("No expected transition from " + status().state);
            await new Promise<void>(resolve => setTimeout(resolve, 0));
        }
    }
    async function ready() {
        controller.enable(true);
        await until(() => jobs.length === 1);
        jobs[0].finish();
        await until(() => status().state === "ready");
    }
    return {controller, state, calls, events, errors, jobs, checks, status, until, ready};
}

it("accepts a live spend at 599s, rejects it at 600s and rechecks history at spend time", async () => {
    const {controller, state, calls, checks} = client();
    const valid = post(signedReceipt(), policy.now + 599);
    state.snapshot = {...policy, now: valid.spent_at, end: policy.now + 1};
    expect(await controller.verify(valid, true)).toBe(valid.spent_at);
    expect(calls[0]).toEqual({name: new TextEncoder().encode(room.name), account: "alice", revision: 9, window: 0x8000000a});
    expect(checks[0].nonce).toBe(nonce);
    state.snapshot.now++;
    await expect(controller.verify(valid, true)).rejects.toThrow("Invalid");
    expect(await controller.verify(valid, false)).toBe(state.snapshot.now);
    for (const spent of [policy.now - 1, policy.now + 600, state.snapshot.now + 1]) {
        await expect(controller.verify({...valid, spent_at: spent}, false)).rejects.toThrow("Invalid");
    }
    expect(checks).toHaveLength(2);
    const tampered = signedReceipt();
    tampered[33] ^= 1;
    await expect(controller.verify(post(tampered), false)).rejects.toThrow("Invalid");
    await expect(controller.verify(post(new Uint8Array()), false)).rejects.toThrow("Invalid");
});

it("requires opt-in and a prepared slot, then replenishes once against the new head", async () => {
    const {controller, state, jobs, status, ready, until} = client();
    expect(state.opened).toBe(false);
    await expect(controller.spend(async () => post())).rejects.toThrow("Prepare");
    controller.enable(true);
    await ready();
    controller.enable(true);
    expect(jobs).toHaveLength(1);
    const delivery = deferred<RoomPost>();
    const sending = controller.spend(async receipt => {
        expect(receipt).toEqual(signedReceipt());
        return delivery.promise;
    });
    expect(status().state).toBe("sending");
    await expect(controller.spend(async () => post())).rejects.toThrow("Prepare");
    state.head = new Uint8Array(16).fill(4);
    state.snapshot = {...policy, revision: 10, effort: 274};
    delivery.resolve(post());
    await sending;
    await until(() => jobs.length === 2);
    expect(jobs[0].signal.aborted).toBe(true);
    expect(jobs[1].quote.effort).toBe(274);
    expect(jobs[1].quote.scope).not.toEqual(jobs[0].quote.scope);
    expect(status().state).toBe("preparing");
});

it("keeps an earned reservation through a retarget and cancels it on reset", async () => {
    const {controller, jobs, status, ready} = client();
    await ready();
    controller.policy({...room, work_revision: 10});
    expect(status().state).toBe("ready");
    controller.policy({...room, work_since: 11, work_revision: 11});
    expect(status().state).toBe("off");
    expect(jobs[0].signal.aborted).toBe(true);
    await expect(controller.spend(async () => post())).rejects.toThrow("Prepare");
    await expect(controller.verify(post(), true)).rejects.toThrow("Invalid");
});

it("does not revive cancelled work or replace a newer slot with a delayed completion", async () => {
    const {controller, jobs, status, until, events, errors} = client();
    controller.enable(true);
    await until(() => jobs.length === 1);
    controller.enable(false);
    expect(jobs[0].signal.aborted).toBe(true);
    controller.enable(true);
    await until(() => jobs.length === 2);
    jobs[0].finish();
    jobs[1].finish();
    await until(() => status().state === "ready");
    expect(events.filter(s => s.state === "ready")).toHaveLength(1);
    expect(errors).toHaveLength(0);
});

it("disabling work while sending prevents automatic replenishment", async () => {
    const {controller, jobs, calls, ready, status} = client();
    await ready();
    const delivery = deferred<RoomPost>();
    const sent = controller.spend(() => delivery.promise);
    controller.enable(false);
    delivery.resolve(post());
    await sent;
    expect(calls).toHaveLength(1);
    expect(jobs).toHaveLength(1);
    expect(status().state).toBe("off");
});

it("closing during a pending quote never starts the worker", async () => {
    const {controller, state, calls, errors} = client();
    const quote = deferred<void>();
    state.hold = quote.promise;
    controller.enable(true);
    expect(calls).toHaveLength(1);
    controller.close();
    quote.resolve();
    await new Promise<void>(resolve => setTimeout(resolve, 0));
    expect(state.opened).toBe(false);
    expect(errors).toHaveLength(0);
});

it("leaves ordinary rooms usable without starting a miner or an administrator report", async () => {
    const {controller, state, status, calls} = client({...room, work_target: 0});
    controller.enable(true);
    controller.report(true);
    expect(status().reporting).toBe(false);
    const result = await controller.spend(async receipt => {
        expect(receipt).toBeUndefined();
        return post(new Uint8Array(), 0);
    });
    await controller.verify(result, true);
    expect(calls).toHaveLength(0);
    expect(state.opened).toBe(false);
});

it("does not replenish or reuse a slot after an ambiguous send failure", async () => {
    const {controller, jobs, calls, ready, status} = client();
    await ready();
    await expect(controller.spend(async () => { throw Error("Lost acknowledgement"); })).rejects.toThrow("Lost acknowledgement");
    expect(status().state).toBe("off");
    expect(jobs[0].signal.aborted).toBe(true);
    await expect(controller.spend(async () => post())).rejects.toThrow("Prepare");
    expect(calls).toHaveLength(1);
});

it("stops reporting on disconnect or loss of administrator rights without starting a miner", async () => {
    const {controller, state, calls, status, errors} = client({...room, admins: ["bob"]});
    controller.report(true);
    expect(calls).toHaveLength(0);
    controller.policy(room);
    const held = deferred<void>();
    state.hold = held.promise;
    controller.report(true);
    expect(status().reporting).toBe(true);
    controller.disconnected();
    expect(status().reporting).toBe(false);
    controller.report(true);
    controller.policy({...room, admins: ["bob"]});
    held.resolve();
    await new Promise<void>(resolve => setTimeout(resolve, 0));
    expect(calls).toHaveLength(2);
    expect(status().reporting).toBe(false);
    expect(state.opened).toBe(false);
    expect(errors).toHaveLength(0);
});
