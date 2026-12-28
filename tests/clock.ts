// Manual clock for a page's local timers only. Never replace browser globals.
import { settle } from "./act";
type Event = { at: number; run: () => void };
const pending = new Map<number, Event>();
let next = 1;
let now = 0;
let fake = false;
let day: number | undefined;
export class Date extends globalThis.Date {
    static now() { return day === undefined ? globalThis.Date.now() : day + now; }
}


export function setTimeout(run: () => void, delay = 0) {
    if (!fake) return globalThis.setTimeout(run, delay);
    const id = next++;
    pending.set(id, {at: now + delay, run});
    return id;
}
export function clearTimeout(id: number) {
    if (!fake) globalThis.clearTimeout(id);
    pending.delete(id);
}
function advanceTimersByTime(ms: number) {
    const end = now + ms;
    for (let i = 0; i < 10000; i++) {
        const first = Array.from(pending).sort((a,b) => a[1].at - b[1].at)[0];
        if (!first || first[1].at > end) {
            now = end;
            return;
        }
        now = first[1].at;
        pending.delete(first[0]);
        first[1].run();
    }
    throw Error("Too many timers");
}
export const clock = {
    now: () => now,
    useFakeTimers(options?: { toFake: string[]; now: number }) {
        pending.clear();
        fake = !options || options.toFake.includes("setTimeout");
        day = options?.now;
        now = 0;
    },
    useRealTimers() { day = undefined; pending.clear(); fake = false; },
    advanceTimersByTime,
    async advanceTimersByTimeAsync(ms: number) {
        await settle(1);
        advanceTimersByTime(ms);
        await settle(1);
    },
};
