import { createRoomMiner, type WorkQuote } from "../../ui/src/rooms/work";
import { suite } from "../spec";

const {it, expect} = suite("lib/room-work");
function reactor() {
    const bytes = (globalThis as typeof globalThis & {
        __psideArtifacts?: Record<string, Uint8Array<ArrayBuffer>>;
    }).__psideArtifacts?.["site/room-miner.wasm"];
    if (!bytes) throw new Error("Build the room miner in PsiDE.");
    return createRoomMiner(bytes);
}

// Offline PoWeR Play vector from the independent room-relay benchmark.
// Synthetic post 800001, @alice, @chat, window 123. No real wallet or round.
const quote: WorkQuote = {
    challenge: Uint8Array.of(255, 52, 57, 39, 120, 163, 45, 196, 76, 172, 46, 17, 141, 208, 11, 67, 62, 194, 44, 77, 94, 95, 79, 52, 250, 223, 64, 252, 184, 30, 119, 23),
    seed: Uint8Array.of(254, 128, 162, 235, 124, 190, 166, 143, 217, 7, 159, 233, 79, 212, 36, 181, 80, 69, 29, 196, 7, 133, 211, 29, 95, 161, 45, 24, 127, 162, 64, 203),
    scope: Uint8Array.of(77, 4, 206, 69, 68, 197, 201, 90, 52, 194, 67, 160, 232, 194, 1, 110, 100, 148, 36, 98, 54, 164, 28, 123, 192, 16, 103, 127, 251, 163, 82, 35),
    program: Uint8Array.of(151, 33, 16, 197, 132, 232, 28, 70, 164, 220, 94, 151, 101, 38, 8, 121, 135, 102, 42, 205, 146, 49, 39, 188, 212, 236, 148, 127, 97, 50, 118, 112),
    owner: 655149500968468480n,
    difficulty: 18,
    window: 123,
    expires: 123 * 420_000 + 600_000,
    effort: 256,
};

it("uses the native 41-byte ticket and a separate lower room threshold", async () => {
    const miner = reactor();
    try {
        const found = await miner.mine(quote, new AbortController().signal);
        expect(found.nonce).toBe(5n);
        expect(found.digest).toEqual(Uint8Array.of(0, 137, 0, 53, 52, 194, 55, 96, 64, 4, 2, 183, 196, 244, 131, 155, 46, 29, 55, 145, 46, 242, 19, 166, 0, 71, 229, 202, 252, 101, 63, 104));
        expect(await miner.verify(quote, found.nonce)).toBe(true);
        expect(await miner.verify({...quote, effort: 478}, found.nonce)).toBe(true);
        expect(await miner.verify({...quote, effort: 479}, found.nonce)).toBe(false);
        expect(await miner.verify({...quote, effort: 1 << 18}, found.nonce)).toBe(false);
        expect(await miner.verify({...quote, program: new Uint8Array()}, found.nonce)).toBe(true);
    } finally { miner.close(); }
});

it("rechecks one nonce against the authenticated owner, scope, challenge and round", async () => {
    const miner = reactor();
    try {
        const empty = new Uint8Array(32);
        expect(await miner.verify(quote, 5n)).toBe(true);
        expect(await miner.verify({...quote, owner: quote.owner + 1n}, 5n)).toBe(false);
        expect(await miner.verify({...quote, scope: empty}, 5n)).toBe(false);
        expect(await miner.verify({...quote, challenge: empty}, 5n)).toBe(false);
        expect(await miner.verify({...quote, difficulty: 19}, 5n)).toBe(false);
        expect(await miner.verify(quote, 5n + (1n << 64n))).toBe(false);
        expect(await miner.verify(quote, -1n)).toBe(false);
        await expect(miner.verify({...quote, program: empty}, 5n)).rejects.toThrow("mining program");
        await expect(miner.verify({...quote, effort: 0}, 5n)).rejects.toThrow("Invalid");
    } finally { miner.close(); }
});

it("cancels a running reservation while continuing to check incoming proofs", async () => {
    const miner = reactor();
    const controller = new AbortController();
    try {
        const work = miner.mine({...quote, effort: 0xffffffff}, controller.signal);
        expect(await miner.verify(quote, 5n)).toBe(true);
        controller.abort();
        await expect(work).rejects.toThrow("AbortError");
        await expect(miner.mine(quote, controller.signal)).rejects.toThrow("AbortError");
        expect(await miner.verify(quote, 5n)).toBe(true);
        const pending = miner.verify(quote, 5n);
        miner.close();
        await expect(pending).rejects.toThrow("closed");
        await expect(miner.verify(quote, 5n)).rejects.toThrow("closed");
    } finally { miner.close(); }
});
