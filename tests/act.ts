// The SDK supplies production React. Flush the work scheduled synchronously
// by each simulated event and hand control back to the browser's task queue
// for effects, transitions, and plugin responses. No global timer stubs.
import { flushSync } from "react-dom";
import type { SeedStore } from "../ui/src/identity";

// Settings reads and writes include a browser digest. Observe that promise
// instead of assuming storage I/O completes in a fixed number of callbacks.
const storage = new Set<Promise<unknown>>();
function track<T>(request: Promise<T>): Promise<T> {
    storage.add(request);
    const done = () => { storage.delete(request); };
    request.then(done, done);
    return request;
}
export function observe(store: SeedStore): SeedStore {
    return {
        read: () => track(store.read()),
        save: seed => track(store.save(seed)),
    };
}

export async function act(work: () => Promise<unknown>) {
    await flushSync(work);
}
const events = new MessageChannel();
const waiting: (() => void)[] = [];
events.port1.onmessage = () => waiting.shift()?.();
function nextTask() {
    return new Promise<void>(resolve => {
        waiting.push(resolve);
        events.port2.postMessage(null);
    });
}
export async function settle(rounds = 20) {
    for (let i = 0; i < rounds; ++i) {
        await nextTask();
        if (storage.size) await Promise.allSettled(storage);
    }
}
