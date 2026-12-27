import { createRuntime, type Command, type Reply } from "./work/jobs";
import type { Found } from "./work/engine";

/** The client resolves the round independently of the sender. Program is
 * its SHA-256 commitment, or empty on networks without PoWeR Play. The
 * controller binds the chain, room, window and expiry (ms) in the challenge
 * and checks the reservation against chain time, including historical reads. */
export type WorkQuote = {
    seed: Uint8Array;
    program: Uint8Array;
    difficulty: number;
    window: number;
    owner: bigint;
    scope: Uint8Array;
    challenge: Uint8Array;
    effort: number;
    expires: number;
};

export interface RoomMiner {
    mine(quote: WorkQuote, signal: AbortSignal): Promise<Found>;
    verify(quote: WorkQuote, nonce: bigint): Promise<boolean>;
    close(): void;
}

/** Constructing this object starts no work. The app uses a dedicated worker.
 * Sandboxed PsiDE tests can supply the same built reactor for this frame. */
export function createRoomMiner(binary?: Uint8Array): RoomMiner {
    let worker: Worker | undefined;
    let next = 0;
    let closed = false;
    const pending = new Map<number, (reply: Reply) => void>();
    const receive = (reply: Reply) => pending.get(reply.id)?.(reply);
    const inline = binary && createRuntime(() => WebAssembly.compile(binary.slice()), receive);

    function stop(reason: string) {
        worker?.terminate();
        worker = undefined;
        for (const [id, complete] of pending) complete({id, error: reason});
    }

    function send(command: Command) {
        if (inline) return inline(structuredClone(command));
        if (!worker) {
            worker = new Worker(new URL("./room-miner.js", import.meta.url), {type: "module"});
            worker.onmessage = (event: MessageEvent<Reply>) => receive(event.data);
            worker.onerror = worker.onmessageerror = () => stop("Room worker unavailable.");
        }
        worker.postMessage(command);
    }

    function run(quote: WorkQuote, nonce?: bigint, signal?: AbortSignal): Promise<Found | undefined> {
        return new Promise((resolve, reject) => {
            if (closed) throw new Error("Room miner closed.");
            signal?.throwIfAborted();
            const id = ++next;
            const cancel = () => {
                pending.delete(id);
                reject(signal?.reason);
                send({id, cancel: true});
            };
            pending.set(id, reply => {
                pending.delete(id);
                signal?.removeEventListener("abort", cancel);
                if ("error" in reply) reject(new Error(reply.error));
                else resolve(reply.proof);
            });
            signal?.addEventListener("abort", cancel, {once: true});
            try { send(nonce === undefined ? {id, quote} : {id, quote, nonce}); }
            catch (error) { receive({id, error: String(error)}); }
        });
    }

    return {
        async mine(quote, signal) {
            const proof = await run(quote, undefined, signal);
            if (!proof) throw new Error("No room proof found.");
            return proof;
        },
        async verify(quote, nonce) {
            return typeof nonce === "bigint" && !!(await run(quote, nonce));
        },
        close() {
            closed = true;
            if (inline) for (const id of pending.keys()) inline({id, cancel: true});
            stop("Room miner closed.");
        },
    };
}
