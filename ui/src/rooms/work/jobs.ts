import type { WorkQuote } from "../work";
import { engineFor, type Engine, type Found } from "./engine";

export type Command = {id: number; quote: WorkQuote; nonce?: bigint} | {id: number; cancel: true};
export type Reply = {id: number; proof?: Found} | {id: number; error: string};

const CHAT = 5597376202496016384n; // accountNumber("chat")
const U64 = 1n << 64n;
const DOMAIN = new TextEncoder().encode("powerplay/app-ticket/v1\0");
const same = (a: Uint8Array, b: Uint8Array) => a.length === b.length && a.every((v, i) => v === b[i]);

// pwp::app_ticket_seed followed by powerplay_core::Ticket::bytes. Leave
// *native* difficulty in the ticket even for much easier room thresholds.
async function ticket(q: WorkQuote) {
    const input = new Uint8Array(DOMAIN.length + 32 + 8 + 32 + 32);
    input.set(DOMAIN);
    input.set(q.seed, DOMAIN.length);
    new DataView(input.buffer).setBigUint64(DOMAIN.length + 32, CHAT, true);
    input.set(q.scope, DOMAIN.length + 40);
    input.set(q.challenge, DOMAIN.length + 72);
    const bytes = new Uint8Array(41);
    bytes.set(new Uint8Array(await crypto.subtle.digest("SHA-256", input)));
    bytes[32] = q.difficulty;
    new DataView(bytes.buffer).setBigUint64(33, q.owner, true);
    return bytes;
}

// Compare all 256 bits as a big-endian integer, including for non-power-of-two
// targets. No floats or truncation at a byte boundary.
function meets(digest: Uint8Array, effort: number) {
    const view = new DataView(digest.buffer, digest.byteOffset, digest.byteLength);
    let n = 0n;
    for (let i = 0; i < 32; i += 8) n = (n << 64n) | view.getBigUint64(i);
    return n * BigInt(effort) < (1n << 256n);
}

type Round = { seed: Uint8Array; program: Uint8Array; engine: Promise<Engine> };

export function createRuntime(load: () => Promise<WebAssembly.Module>, post: (reply: Reply) => void) {
    let module: Promise<WebAssembly.Module> | undefined;
    const cache: Round[] = [];
    const active = new Set<number>();

    function engine({seed, program}: WorkQuote) {
        const old = cache.find(r => same(seed, r.seed) && same(program, r.program));
        if (old) return old.engine;
        module ??= load().catch(error => { module = undefined; throw error; });
        const compiled = module.then(m => engineFor(m, seed, program.length ? program : undefined));
        const round = {seed, program, engine: compiled};
        cache.unshift(round);
        if (cache.length > 4) cache.pop();
        compiled.catch(() => {
            const i = cache.indexOf(round);
            if (i !== -1) cache.splice(i, 1);
        });
        return compiled;
    }

    async function run(id: number, q: WorkQuote, nonce?: bigint): Promise<Found | undefined> {
        if (q.seed.length !== 32 || (q.program.length !== 0 && q.program.length !== 32) ||
            q.scope.length !== 32 || q.challenge.length !== 32 || q.owner <= 0n || q.owner >= U64 ||
            !Number.isInteger(q.difficulty) || q.difficulty < 4 || q.difficulty > 64 ||
            !Number.isInteger(q.effort) || q.effort < 1 || q.effort > 0xffffffff)
            throw new Error("Invalid room work quote.");
        if (nonce !== undefined && (nonce < 0n || nonce >= U64 - 1n)) return;
        const [miner, bytes] = await Promise.all([engine(q), ticket(q)]);
        if (nonce !== undefined) {
            // Verification never starts a search, even for invalid proofs.
            if (!active.has(id)) return;
            const {tried, best} = miner.search(bytes, nonce, 1);
            return tried === 1 && best.nonce === nonce && meets(best.digest, q.effort) ? best : undefined;
        }
        // Eight attempts per slice leave time for incoming verification and
        // cancellation. The caller also aborts when its reservation expires.
        const tasks = new MessageChannel();
        try {
            let first = 0;
            while (active.has(id)) {
                const {tried, best} = miner.search(bytes, BigInt(first), 8);
                if (!tried) throw new Error("Room miner made no progress.");
                if (meets(best.digest, q.effort)) return best;
                first += tried;
                await new Promise<void>(resolve => {
                    tasks.port1.onmessage = () => resolve();
                    tasks.port2.postMessage(null);
                });
            }
        } finally {
            tasks.port1.close();
            tasks.port2.close();
        }
    }

    return (command: Command) => {
        const {id} = command;
        if ("cancel" in command) { active.delete(id); return; }
        active.add(id);
        run(id, command.quote, command.nonce).then(proof => {
            if (active.delete(id)) post(proof ? {id, proof} : {id});
        }, error => {
            if (active.delete(id)) post({id, error: error instanceof Error ? error.message : String(error)});
        });
    };
}
