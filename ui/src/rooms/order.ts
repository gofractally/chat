import type { RoomPost } from "../plugin";

// Every causal edge advances the signed clock. Concurrent posts with
// identical clocks sort by the bytes of their fixed-width, lowercase ID.
export function compare(a: Pick<RoomPost, "at_ms" | "tick" | "id">, b: Pick<RoomPost, "at_ms" | "tick" | "id">) {
    return Number(a.at_ms) - Number(b.at_ms) || a.tick - b.tick || (a.id < b.id ? -1 : a.id > b.id ? 1 : 0);
}
